//! Phase 8 construction benchmarks: the frozen series, the scorer, the run
//! preparer and the ledger.
//!
//! The scorer reads only what a game engine would: the delivered GLB, decoded
//! and played back by the engine's independent GLB reader. It never rebuilds
//! from a recipe, and a recipe is used only to name chains in the motion audit.
//! The frozen briefs' measures are not changed here: `body_length` and
//! `ground` below are the scorer's recorded reading of their wording.
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::math::round_dp;
use gb_render::scene::{GlbAsset, Scene};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Files whose bytes define the series. A change to any of them starts a new
/// baseline, so `validate` fails until the lock is regenerated on purpose.
pub const FROZEN: [&str; 3] = ["rules.json", "briefs.json", "runner.json"];
/// The acceptance measures this scorer implements. A brief naming another one
/// cannot be scored, which `validate` reports instead of skipping it.
pub const MEASURES: [&str; 2] = ["height_to_length", "ground_contacts"];
const CAMERAS: [&str; 4] = ["side", "front", "top", "three_quarter"];

fn read_json(p: &Path) -> Result<Value> {
    serde_json::from_slice(&std::fs::read(p).with_context(|| p.display().to_string())?).with_context(|| format!("{} is not valid JSON", p.display()))
}

fn sha256(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }

/// The repository root: `--repo`, else the first directory from here up that
/// holds `docs/benchmarks/rules.json`.
pub fn repo_root(given: Option<&str>) -> Result<PathBuf> {
    let ok = |p: &Path| p.join("docs/benchmarks/rules.json").is_file();
    if let Some(p) = given {
        let p = PathBuf::from(p);
        ensure!(ok(&p), "{} has no docs/benchmarks/rules.json", p.display());
        return Ok(p);
    }
    let mut here = std::env::current_dir()?;
    loop {
        if ok(&here) { return Ok(here); }
        if !here.pop() { bail!("no docs/benchmarks/rules.json above the current directory; pass --repo DIR"); }
    }
}

fn bench(repo: &Path) -> PathBuf { repo.join("docs/benchmarks") }

/// Write `lock.json`: the SHA-256 of every frozen file.
pub fn lock(repo: &Path, series: &str) -> Result<Value> {
    let dir = bench(repo);
    let mut files = BTreeMap::new();
    for f in FROZEN { files.insert(f.to_owned(), sha256(&std::fs::read(dir.join(f)).with_context(|| f.to_owned())?)); }
    let v = json!({"format": "globberator.benchmark-lock", "version": 1, "series": series, "files": files,
        "note": "Regenerate with `globberator benchmark lock --series NAME` only to start a new series. A new series is never compared with the old one."});
    std::fs::write(dir.join("lock.json"), crate::jsfmt::pretty(&v) + "\n")?;
    Ok(v)
}

/// Check the frozen files against the lock and the briefs for completeness.
pub fn validate(repo: &Path) -> Result<Value> {
    let dir = bench(repo);
    let mut errors: Vec<String> = vec![];
    let lock = read_json(&dir.join("lock.json"))?;
    let mut files = vec![];
    for f in FROZEN {
        let now = sha256(&std::fs::read(dir.join(f)).with_context(|| f.to_owned())?);
        let locked = lock["files"][f].as_str().unwrap_or("");
        if now != locked { errors.push(format!("{f} changed since the series was frozen ({}); a change starts a new series", lock["series"])); }
        files.push(json!({"file": f, "sha256": now, "frozen": now == locked}));
    }
    let rules = read_json(&dir.join("rules.json"))?;
    let briefs = read_json(&dir.join("briefs.json"))?;
    let runner = read_json(&dir.join("runner.json"))?;
    if rules["agent"]["model"] != runner["agent"]["model"] || rules["agent"]["effort"] != runner["agent"]["effort"] {
        errors.push("runner.json names a different agent than rules.json: no substitution".into());
    }
    let mut ids = vec![];
    for b in briefs["briefs"].as_array().context("briefs.briefs")? {
        let id = b["id"].as_str().unwrap_or("?").to_owned();
        if ids.contains(&id) { errors.push(format!("{id}: duplicate brief")); }
        ids.push(id.clone());
        let actions: Vec<&str> = b["actions"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if actions.first() != Some(&"idle") { errors.push(format!("{id}: actions must start with idle")); }
        for c in b["cameras"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !CAMERAS.contains(&c) { errors.push(format!("{id}: camera {c} is not one of {CAMERAS:?}")); }
        }
        if b["scale"]["body_length_m"].as_f64().is_none_or(|x| x <= 0.) { errors.push(format!("{id}: scale.body_length_m")); }
        for a in b["acceptance"].as_array().into_iter().flatten() {
            let m = a["id"].as_str().unwrap_or("?");
            if !MEASURES.contains(&m) { errors.push(format!("{id}: acceptance {m} has no scorer; add it before the freeze")); }
            let r: Vec<f64> = a["range"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            if r.len() != 2 || r[0] > r[1] { errors.push(format!("{id}: {m} range")); }
            if m == "ground_contacts" && actions.len() < 2 { errors.push(format!("{id}: ground_contacts needs a locomotion action after idle")); }
        }
    }
    Ok(json!({"ok": errors.is_empty(), "series": lock["series"], "files": files, "briefs": ids, "errors": errors,
        "agent": rules["agent"]["model"], "effort": rules["agent"]["effort"]}))
}

fn brief(repo: &Path, id: &str) -> Result<Value> {
    let b = read_json(&bench(repo).join("briefs.json"))?;
    b["briefs"].as_array().into_iter().flatten().find(|x| x["id"] == id).cloned().ok_or_else(|| anyhow!("no brief {id:?}"))
}

fn num(v: &Value) -> f64 { v.as_f64().unwrap_or(0.) }

/// Whether `value` meets `[lo, hi]` widened by `tolerance` each side.
pub fn within(value: f64, range: &[f64], tolerance: f64) -> bool { value >= range[0] - tolerance && value <= range[1] + tolerance }

/// The first action after idle that the brief lists: the locomotion frame.
pub fn locomotion_action(actions: &[&str]) -> Option<String> {
    actions.iter().skip_while(|a| **a == "idle").next().map(|s| s.to_string())
}

/// Merged ground feet of one pose: for each, its raw `(mesh, vertex)` members
/// (every vertex, not one per welded position) and the welded positions.
struct Feet { groups: Vec<Vec<usize>>, pos: Vec<[f64; 3]>, raw: Vec<Vec<(usize, usize)>> }

fn feet_of(scene: &Scene, threshold: f64, merge: f64) -> Feet {
    let q = |p: &[f32]| [0, 1, 2].map(|k| (p[k] as f64 / 1e-5).round() as i64);
    let mut ids: HashMap<[i64; 3], usize> = HashMap::new();
    let mut pos: Vec<[f64; 3]> = vec![];
    let mut raw: Vec<Vec<(usize, usize)>> = vec![];
    let mut tris: Vec<[usize; 3]> = vec![];
    for (mi, m) in scene.meshes.iter().enumerate() {
        let map: Vec<usize> = m.positions.chunks_exact(3).enumerate().map(|(vi, p)| {
            let n = ids.len();
            let id = *ids.entry(q(p)).or_insert_with(|| { pos.push([p[0] as f64, p[1] as f64, p[2] as f64]); raw.push(vec![]); n });
            raw[id].push((mi, vi));
            id
        }).collect();
        tris.extend(m.indices.chunks_exact(3).map(|t| [map[t[0] as usize], map[t[1] as usize], map[t[2] as usize]]));
    }
    let mut parent: Vec<usize> = (0..pos.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize { while p[x] != x { p[x] = p[p[x]]; x = p[x]; } x }
    let low: Vec<bool> = pos.iter().map(|p| p[1] <= threshold).collect();
    let mut members: Vec<usize> = vec![];
    for t in &tris {
        if !t.iter().all(|&v| low[v]) { continue; }
        members.extend(t);
        for k in 1..3 { let (a, b) = (find(&mut parent, t[0]), find(&mut parent, t[k])); if a != b { parent[a] = b; } }
    }
    members.sort_unstable();
    members.dedup();
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for v in members { let r = find(&mut parent, v); groups.entry(r).or_default().push(v); }
    let mut regions: Vec<Vec<usize>> = groups.into_values().collect();
    // Merge regions into feet: single linkage on the nearest vertex pair.
    let gap = |a: &[usize], b: &[usize]| {
        let mut d = f64::INFINITY;
        for &i in a { for &j in b { d = d.min((pos[i][0] - pos[j][0]).hypot(pos[i][2] - pos[j][2])); } }
        d
    };
    'again: loop {
        for i in 0..regions.len() {
            for j in i + 1..regions.len() {
                if gap(&regions[i], &regions[j]) <= merge {
                    let moved = regions.remove(j);
                    regions[i].extend(moved);
                    continue 'again;
                }
            }
        }
        break;
    }
    let raws = regions.iter().map(|g| g.iter().flat_map(|&v| raw[v].iter().copied()).collect()).collect();
    Feet { groups: regions, pos, raw: raws }
}

/// Ground contacts: surface regions within `threshold` of the floor, merged
/// into feet. A region is a connected set of triangles whose three corners are
/// all that low, with coincident vertices (UV and normal splits) welded first.
/// An arched paw touches as a heel and a toe at that threshold, so regions
/// whose nearest vertices are within `merge` on the ground plane are one foot.
pub fn ground_regions(scene: &Scene, threshold: f64, merge: f64) -> Vec<Value> {
    let Feet { groups: regions, pos, .. } = feet_of(scene, threshold, merge);
    let mut out: Vec<Value> = regions.iter().map(|g| {
        let n = g.len() as f64;
        let c = g.iter().fold([0.; 3], |a, &v| [a[0] + pos[v][0] / n, a[1] + pos[v][1] / n, a[2] + pos[v][2] / n]);
        json!({"vertices": g.len(), "centroid": c.map(|x| round_dp(x, 4)), "lowestY": round_dp(g.iter().map(|&v| pos[v][1]).fold(f64::INFINITY, f64::min), 5)})
    }).collect();
    out.sort_by(|a, b| a["centroid"][2].as_f64().unwrap().total_cmp(&b["centroid"][2].as_f64().unwrap()).then(a["centroid"][0].as_f64().unwrap().total_cmp(&b["centroid"][0].as_f64().unwrap())));
    out
}

/// Samples of the locomotion clip the support protocol reads.
pub const SUPPORT_SAMPLES: usize = 32;
/// A region counts as an intended support when it is on the ground in at least
/// this share of the samples. A knee brushing the floor once is incidental.
pub const MIN_STANCE_FRACTION: f64 = 0.1;

/// The support protocol: how many distinct intended support regions the clip
/// stands on, read over the whole cycle and so independent of the phase at
/// which the loop starts. A foot is identified by where its vertices sit in the
/// rest pose, not by where it happens to be in a frame. For each region:
/// the share of samples on the ground, its stance. The count of regions that
/// are on the ground together at a sample is reported separately and is not
/// the gate. `phase` rotates the sample times around the loop.
pub fn support_protocol(glb: &GlbAsset, clip: &str, rest: &Scene, body_length: f64, samples: usize, phase: f64) -> Result<Value> {
    let d = glb.animation_duration(clip).unwrap_or(0.);
    ensure!(d > 0., "{clip} has no duration");
    let (threshold, merge) = (0.01 * body_length, 0.05 * body_length);
    let rest_xz = |m: usize, v: usize| { let p = &rest.meshes[m].positions; [p[3 * v] as f64, p[3 * v + 2] as f64] };
    // Per sample, the raw vertices on the ground, as merged feet.
    let mut per_sample: Vec<Vec<Vec<(usize, usize)>>> = vec![];
    for k in 0..samples {
        let t = ((phase + k as f64 / samples as f64).rem_euclid(1.0)) * d;
        let s = glb.scene(0, Some(clip), t, false)?;
        per_sample.push(feet_of(&s, threshold, merge).raw);
    }
    // Identity: single-linkage clusters of every vertex that was ever down,
    // by its rest-pose position on the ground plane.
    let mut ever: Vec<(usize, usize)> = per_sample.iter().flatten().flatten().copied().collect();
    ever.sort_unstable();
    ever.dedup();
    let pts: Vec<[f64; 2]> = ever.iter().map(|&(m, v)| rest_xz(m, v)).collect();
    let mut parent: Vec<usize> = (0..ever.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize { while p[x] != x { p[x] = p[p[x]]; x = p[x]; } x }
    let cell = merge.max(1e-9);
    let mut grid: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (i, p) in pts.iter().enumerate() { grid.entry([(p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64]).or_default().push(i); }
    for (i, p) in pts.iter().enumerate() {
        let (cx, cz) = ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
        for dx in -1..=1 { for dz in -1..=1 {
            for &j in grid.get(&[cx + dx, cz + dz]).into_iter().flatten() {
                if j > i && (p[0] - pts[j][0]).hypot(p[1] - pts[j][1]) <= merge { let (a, b) = (find(&mut parent, i), find(&mut parent, j)); if a != b { parent[a] = b; } }
            }
        } }
    }
    let index: HashMap<(usize, usize), usize> = ever.iter().enumerate().map(|(i, &v)| (v, i)).collect();
    let mut cluster_of: Vec<usize> = vec![0; ever.len()];
    let mut ids: BTreeMap<usize, usize> = BTreeMap::new();
    for i in 0..ever.len() { let r = find(&mut parent, i); let n = ids.len(); cluster_of[i] = *ids.entry(r).or_insert(n); }
    let n_clusters = ids.len();
    let mut down: Vec<Vec<bool>> = vec![vec![false; samples]; n_clusters];
    for (k, feet) in per_sample.iter().enumerate() {
        for foot in feet { for v in foot { down[cluster_of[index[v]]][k] = true; } }
    }
    let mut regions: Vec<Value> = vec![];
    let mut intended: Vec<usize> = vec![];
    for c in 0..n_clusters {
        let members: Vec<&[f64; 2]> = ever.iter().enumerate().filter(|(i, _)| cluster_of[*i] == c).map(|(i, _)| &pts[i]).collect();
        let n = members.len() as f64;
        let at = [members.iter().map(|p| p[0]).sum::<f64>() / n, members.iter().map(|p| p[1]).sum::<f64>() / n];
        let stance = down[c].iter().filter(|&&x| x).count();
        let fraction = stance as f64 / samples as f64;
        let ok = fraction >= MIN_STANCE_FRACTION;
        if ok { intended.push(c); }
        regions.push(json!({"restXZ": at.map(|x| round_dp(x, 4)), "vertices": members.len(), "stanceSamples": stance, "stanceFraction": round_dp(fraction, 3), "intended": ok}));
    }
    regions.sort_by(|a, b| a["restXZ"][1].as_f64().unwrap().total_cmp(&b["restXZ"][1].as_f64().unwrap()).then(a["restXZ"][0].as_f64().unwrap().total_cmp(&b["restXZ"][0].as_f64().unwrap())));
    let concurrent: Vec<usize> = (0..samples).map(|k| intended.iter().filter(|&&c| down[c][k]).count()).collect();
    let first_frame = {
        let s = glb.scene(0, Some(clip), 0., false)?;
        ground_regions(&s, threshold, merge).len()
    };
    Ok(json!({"clip": clip, "samples": samples, "phaseOffset": round_dp(phase, 4), "floor": "y = 0 of the exported scene",
        "threshold": round_dp(threshold, 5), "bodyLength": round_dp(body_length, 5), "mergeWithin": round_dp(merge, 5), "minStanceFraction": MIN_STANCE_FRACTION,
        "count": intended.len(), "regions": regions,
        "concurrent": {"min": concurrent.iter().min(), "max": concurrent.iter().max(), "mean": round_dp(concurrent.iter().sum::<usize>() as f64 / samples as f64, 3),
            "note": "intended supports on the ground together at a sample; reported, not gated"},
        "diagnostic": {"firstFrame": first_frame, "atRest": ground_regions(rest, threshold, merge).len(),
            "note": "the literal first-frame and rest counts depend on the gait's phase and pose there; kept to compare with the protocol, never gated"}}))
}

fn finite_scene(s: &Scene) -> bool { s.meshes.iter().all(|m| m.positions.iter().all(|x| x.is_finite())) }

/// A clip's playback integrity: positive duration, every sampled pose finite.
fn playback(glb: &GlbAsset, name: &str) -> Value {
    let d = glb.animation_duration(name).unwrap_or(0.);
    if d <= 0. { return json!({"plays": false, "reason": "zero duration", "duration": d}); }
    let keys = crate::motion_audit::key_times(glb, name).unwrap_or_default();
    let step = (keys.len() / 12).max(1);
    let mut times: Vec<f64> = keys.iter().step_by(step).copied().collect();
    times.extend([0., d, 0.5 * d]);
    for &t in &times {
        match glb.scene(0, Some(name), t, false) {
            Ok(s) if finite_scene(&s) => {}
            Ok(_) => return json!({"plays": false, "reason": format!("non-finite vertex at t={t:.4}"), "duration": d}),
            Err(e) => return json!({"plays": false, "reason": format!("{e:#}"), "duration": d}),
        }
    }
    json!({"plays": true, "duration": round_dp(d, 4), "samples": times.len(), "keys": keys.len()})
}

fn verified_report_bytes(run: &Path, finish: Option<&Value>) -> Result<Option<Vec<u8>>> {
    let Some(finish) = finish else { return Ok(None); };
    let Some(expected) = finish["delivery"]["self_report_sha256"].as_str() else { return Ok(None); };
    let bytes = std::fs::read(run.join("self_report.json")).context("reading runner-collected self_report.json")?;
    ensure!(expected == sha256(&bytes), "self-report differs from recorded digest");
    Ok(Some(bytes))
}

fn parse_report(bytes: Option<&[u8]>) -> Result<Value> {
    let Some(bytes) = bytes else { return Ok(Value::Null); };
    let report: Value = serde_json::from_slice(bytes)?;
    ensure!(report.is_object(), "self-report must be a JSON object");
    Ok(report)
}

fn assistance(report: &Value, finish: Option<&Value>) -> Vec<Value> {
    let mut entries = report["assisted_with"].as_array().cloned().unwrap_or_default();
    if finish.is_some_and(|f| f["engine_binary_changed"] == true) {
        entries.push(json!("an engine change made for the subject"));
    }
    entries
}

/// Score one run record under the runner's directory. The record holds what the
/// runner wrote (`start.json`, `finish.json`), the delivery it collected from
/// the agent's folder (`delivery/`, `self_report.json`), and the reviewer's
/// `review.json`. The agent's own folder is never read here. Nothing reads a
/// recipe except to name audit chains.
pub fn score(run: &Path, repo: &Path, render: bool) -> Result<Value> {
    let rules = read_json(&bench(repo).join("rules.json"))?;
    let start = read_json(&run.join("start.json")).context("start.json is the runner's record of the start; see `benchmark start`")?;
    let finish = if run.join("finish.json").is_file() { Some(read_json(&run.join("finish.json"))?) } else { None };
    let id = start["brief"].as_str().context("start.json brief")?.to_owned();
    let b = brief(repo, &id)?;
    let mut problems: Vec<String> = vec![];
    let report = verified_report_bytes(run, finish.as_ref());
    let selfr = parse_report(report.as_ref().ok().and_then(|b| b.as_deref())).unwrap_or_else(|e| {
        problems.push(format!("ignoring unusable author self-report: {e}"));
        Value::Null
    });
    // The series is the frozen agent; a different one is not scored into it.
    let agent_ok = start["agent"]["model"] == rules["agent"]["model"] && start["agent"]["effort"] == rules["agent"]["effort"];
    if !agent_ok { problems.push(format!("agent {} / {} is not the frozen {} / {}", start["agent"]["model"], start["agent"]["effort"], rules["agent"]["model"], rules["agent"]["effort"])); }
    let outcome = match &finish { None => "unfinished".to_owned(), Some(f) => f["outcome"].as_str().unwrap_or("fail").to_owned() };
    let engine_changed = finish.as_ref().is_some_and(|f| f["engine_binary_changed"] == true);
    if engine_changed { problems.push("the engine binary in the agent's folder differs from the prepared one: an engine change marks the run assisted".into()); }
    let assisted_with = assistance(&selfr, finish.as_ref());
    let blocked: Vec<Value> = selfr["blocked_requirements"].as_array().cloned().unwrap_or_default();
    let glb_path = run.join("delivery/creature.glb");
    let actions: Vec<&str> = b["actions"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut run_record: serde_json::Map<String, Value> = ["attempts", "build_minutes", "review_minutes", "tool_calls", "peak_memory_mb",
        "feedback_before_first_score", "external_interventions", "unsupported_controls", "first_geometry_choice"]
        .iter().map(|k| (k.to_string(), selfr[*k].clone())).collect();
    run_record.insert("kind".into(), start["kind"].clone());
    run_record.insert("assisted_with".into(), json!(assisted_with));
    run_record.insert("blocked_requirements".into(), json!(&blocked));
    run_record.insert("wall_clock_minutes".into(), finish.as_ref().map(|f| f["elapsed_minutes"].clone()).unwrap_or(Value::Null));
    run_record.insert("hardware".into(), start["hardware"].clone());
    let mut card = json!({"format": "globberator.benchmark-score", "version": 1, "brief": id, "outcome": outcome, "kind": start["kind"],
        "engineRevision": start["engine"]["revision"], "libraryLock": start["library_lock"], "problems": problems,
        "runner": {"startedAt": start["started_at"], "finishedAt": finish.as_ref().map(|f| f["finished_at"].clone()), "elapsedMinutes": finish.as_ref().map(|f| f["elapsed_minutes"].clone()),
            "claimedOutcome": finish.as_ref().map(|f| f["claimed_outcome"].clone()), "agent": start["agent"], "hardware": start["hardware"]}});
    card["recorded"] = json!({"runRecord": &run_record});
    if let Err(e) = report {
        let reason = format!("invalid collected self-report record: {e:#}");
        card["problems"].as_array_mut().unwrap().push(json!(&reason));
        card["status"] = json!(if agent_ok { "invalid_record" } else { "invalid_series" });
        card["automatic"] = json!({"pass": false, "reason": reason});
        card["review"] = json!({"state": "not_applicable"});
        std::fs::write(run.join("score.json"), crate::jsfmt::pretty(&card) + "\n")?;
        return Ok(card);
    }
    let collected_bytes = glb_path.is_file().then(|| std::fs::read(&glb_path)).transpose()?;
    // The collected export must be the one the runner hashed when it finished the run.
    if let Some(f) = &finish {
        if collected_bytes.as_ref().is_some_and(|bytes| f["delivery"]["glb_sha256"].as_str() != Some(sha256(bytes).as_str())) {
            card["problems"].as_array_mut().unwrap().push(json!("delivery/creature.glb differs from the digest the runner recorded at finish"));
            card["status"] = json!(if agent_ok { "fail" } else { "invalid_series" });
            card["automatic"] = json!({"pass": false, "reason": "the collected export does not match the runner's digest"});
            card["review"] = json!({"state": "not_applicable"});
            std::fs::write(run.join("score.json"), crate::jsfmt::pretty(&card) + "\n")?;
            return Ok(card);
        }
    }
    // A run that did not finish, or delivered nothing, is a fail in the denominator.
    if outcome != "completed" || !glb_path.is_file() {
        let status = if !agent_ok { "invalid_series" } else { match outcome.as_str() { "timeout" => "timeout", "crash" => "crash", "blocked" => "blocked", "unfinished" => "unfinished", _ => "fail" } };
        card["status"] = json!(status);
        card["automatic"] = json!({"pass": false, "reason": if outcome == "unfinished" { "started, and the runner recorded no finish".to_owned() } else if glb_path.is_file() { format!("run outcome {outcome}") } else { "no delivery/creature.glb".to_owned() }});
        card["review"] = json!({"state": "not_applicable"});
        std::fs::write(run.join("score.json"), crate::jsfmt::pretty(&card) + "\n")?;
        return Ok(card);
    }
    let bytes = collected_bytes.context("missing collected GLB")?;
    let decoded = GlbAsset::load(&bytes).and_then(|g| g.scene(0, None, 0., false).map(|r| (g, r)));
    let (glb, rest) = match decoded {
        Ok(x) => x,
        Err(e) => {
            card["status"] = json!(if agent_ok { "fail" } else { "invalid_series" });
            card["automatic"] = json!({"pass": false, "reason": format!("the delivered GLB does not decode: {e:#}")});
            card["review"] = json!({"state": "not_applicable"});
            std::fs::write(run.join("score.json"), crate::jsfmt::pretty(&card) + "\n")?;
            return Ok(card);
        }
    };
    let (lo, hi) = rest.bounds();
    let (height, length, width) = (hi[1] - lo[1], hi[2] - lo[2], hi[0] - lo[0]);
    let declared = num(&b["scale"]["body_length_m"]);
    let mut measurements = vec![];
    let mut all_pass = true;
    for a in b["acceptance"].as_array().into_iter().flatten() {
        let range: Vec<f64> = a["range"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let tol = num(&a["tolerance"]);
        let m = a["id"].as_str().unwrap_or("");
        let (value, detail, evaluated) = match m {
            "height_to_length" => {
                let ratio = if length > 1e-9 { height / length } else { f64::NAN };
                (ratio, json!({"height": round_dp(height, 5), "length": round_dp(length, 5), "width": round_dp(width, 5),
                    "axis": "the engine's forward axis (+Z); width is recorded to show an ambiguous axis", "floorY": round_dp(lo[1], 5)}), ratio.is_finite())
            }
            "ground_contacts" => match locomotion_action(&actions).filter(|n| glb.animation_names().contains(n)) {
                Some(clip) => match support_protocol(&glb, &clip, &rest, length.max(1e-9), SUPPORT_SAMPLES, 0.) {
                    Ok(p) => (p["count"].as_f64().unwrap_or(0.), p, true),
                    Err(e) => (f64::NAN, json!({"reason": format!("{e:#}")}), false),
                },
                None => (f64::NAN, json!({"reason": "the brief's locomotion clip is not in the GLB"}), false),
            },
            other => (f64::NAN, json!({"reason": format!("no scorer for {other}")}), false),
        };
        let pass = evaluated && within(value, &range, tol);
        all_pass &= pass;
        measurements.push(json!({"id": m, "measure": a["measure"], "range": range, "tolerance": tol, "value": if value.is_finite() { json!(round_dp(value, 5)) } else { Value::Null },
            "evaluated": evaluated, "pass": pass, "detail": detail}));
    }
    // Required actions: each a clip that decodes, plays, and passes the export
    // gates that block it (loop closure, planted feet, skin below the floor).
    let names = glb.animation_names();
    let present: Vec<String> = actions.iter().filter(|a| names.iter().any(|n| n == *a)).map(|a| a.to_string()).collect();
    let gates = crate::gates::export_clip_gates(&glb, &present);
    let mut clips = vec![];
    for act in &actions {
        let is_present = names.iter().any(|n| n == act);
        let p = if is_present { playback(&glb, act) } else { json!({"plays": false, "reason": "no such clip"}) };
        let g = match &gates { Ok(g) => g["clips"][*act].clone(), Err(e) => json!({"pass": false, "failures": [{"gate": "export gates", "detail": format!("{e:#}")}]}) };
        let blocked_by = if is_present && p["plays"] == true { g["failures"].clone() } else { json!([]) };
        let pass = is_present && p["plays"] == true && g["pass"] != false;
        all_pass &= pass;
        clips.push(json!({"action": act, "present": is_present, "pass": pass, "playback": p, "blockingFailures": blocked_by}));
    }
    let structure = gates.as_ref().ok().map(|g| g["structure"].clone()).unwrap_or(Value::Null);
    if structure.as_array().is_some_and(|a| !a.is_empty()) { all_pass = false; }
    // Recorded, not gated: findings the independent audit raises on the export.
    let recipe = ["delivery/recipe.json"].iter().map(|r| run.join(r)).find(|p| p.is_file())
        .and_then(|p| gb_core::Recipe::load(&p).ok());
    let audit = crate::motion_audit::audit(&glb, recipe.as_ref(), None, &Default::default());
    let (findings, audit_error) = match &audit { Ok(r) => (r["findings"].as_array().cloned().unwrap_or_default(), Value::Null), Err(e) => (vec![], json!(format!("{e:#}"))) };
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for f in &findings { *by_kind.entry(f["kind"].as_str().unwrap_or("?").to_owned()).or_default() += 1; }
    let j = &glb.glb.json;
    let lods = glb.mesh_nodes();
    let triangles: usize = rest.meshes.iter().map(|m| m.indices.len() / 3).sum();
    let vertices: usize = rest.meshes.iter().map(|m| m.positions.len() / 3).sum();
    let joints = j["skins"][0]["joints"].as_array().map_or(0, Vec::len);
    // Views and playback sheets for the independent reviewer, named by role only.
    let mut views = json!([]);
    if render {
        let out = run.join("score/review");
        std::fs::create_dir_all(&out)?;
        let g = glb_path.to_string_lossy().to_string();
        let cams: Vec<String> = b["cameras"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        let argv = |extra: &[&str]| -> Vec<String> { ["render", "--glb", &g, "--size", "640x420"].iter().map(|s| s.to_string()).chain(extra.iter().map(|s| s.to_string())).collect() };
        let mut made = vec![];
        let mut a = argv(&["--out", out.join("views").to_str().unwrap(), "--views", &cams.join(",")]);
        if let Ok(r) = crate::cmd::dispatch(&std::mem::take(&mut a)) { made.push(json!({"kind": "views", "cameras": cams, "render": r["files"].clone()})); }
        for act in &actions {
            if !names.iter().any(|n| n == act) { continue; }
            let dir = out.join(format!("clip_{act}"));
            let a = argv(&["--out", dir.to_str().unwrap(), "--views", "side", "--clip", act, "--frames", "6"]);
            if let Ok(r) = crate::cmd::dispatch(&a) { made.push(json!({"kind": "clip", "action": act, "render": r["files"].clone()})); }
        }
        views = json!(made);
    }
    let review = review_state(run, &b)?;
    let automatic = json!({"pass": all_pass, "measurements": measurements, "actions": clips, "exportStructure": structure});
    // A requirement listed as blocked is unmet by definition: the run cannot be a pass.
    let status = if !agent_ok { "invalid_series" } else if !all_pass { "fail" } else if !blocked.is_empty() { "blocked" } else {
        match review["state"].as_str() { Some("passed") => "pass", Some("failed") => "fail", _ => "pending_review" }
    };
    card["status"] = json!(status);
    card["automatic"] = automatic;
    card["review"] = review;
    card["recorded"] = json!({
        "scale": {"declaredBodyLengthM": declared, "measuredLengthM": round_dp(length, 4), "ratio": round_dp(length / declared, 3)},
        "exportBytes": bytes.len(), "sha256": sha256(&bytes), "lods": lods.len(), "vertices": vertices, "triangles": triangles, "joints": joints,
        "clips": names, "auditFindings": by_kind, "auditError": audit_error,
        "runRecord": run_record,
        "reviewViews": views});
    card["problems"] = json!(problems);
    std::fs::write(run.join("score.json"), crate::jsfmt::pretty(&card) + "\n")?;
    Ok(card)
}

/// The reviewer's record: who they are, what they named without being told the
/// method, and per required feature whether the camera views show it.
fn review_state(run: &Path, b: &Value) -> Result<Value> {
    let p = run.join("review.json");
    if !p.is_file() { return Ok(json!({"state": "pending", "needs": {"names_subject": "the subject or its defining features, before the method is revealed", "features": b["required_features"]}})); }
    let r = read_json(&p)?;
    let features: Vec<&str> = b["required_features"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let seen: Vec<bool> = features.iter().map(|f| r["features"][f].as_bool().unwrap_or(false)).collect();
    let complete = features.iter().all(|f| r["features"][f].is_boolean()) && r["names_subject"].is_boolean() && r["recorded_before_reveal"] == true;
    if !complete { return Ok(json!({"state": "incomplete", "reviewer": r["reviewer"], "reason": "every feature, names_subject and recorded_before_reveal must be recorded"})); }
    let pass = seen.iter().all(|&x| x) && r["names_subject"] == true;
    Ok(json!({"state": if pass { "passed" } else { "failed" }, "reviewer": r["reviewer"], "features": r["features"], "namesSubject": r["names_subject"],
        "observations": r["observations"], "defects": r["defects"]}))
}

/// Seconds since the Unix epoch, now.
fn now_secs() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

/// `YYYY-MM-DDTHH:MM:SSZ` for a Unix time (days from civil, proleptic Gregorian).
pub fn rfc3339(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The inverse of `rfc3339`, for UTC times written by it.
pub fn parse_rfc3339(t: &str) -> Result<i64> {
    let b = t.as_bytes();
    ensure!(b.len() == 20 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':' && b[16] == b':' && b[19] == b'Z', "{t:?} is not YYYY-MM-DDTHH:MM:SSZ");
    let n = |r: std::ops::Range<usize>| t[r].parse::<i64>().with_context(|| format!("{t:?}"));
    let (y, m, d, hh, mm, ss) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Ok((era * 146097 + doe - 719468) * 86400 + hh * 3600 + mm * 60 + ss)
}

/// Every record directory (one holding `start.json`) under `dirs`, which are
/// runner directories (with `runs/`), the `runs/` folder, or records themselves.
fn records(dirs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut found = vec![];
    let mut stack: Vec<PathBuf> = dirs.to_vec();
    while let Some(d) = stack.pop() {
        if d.join("start.json").is_file() { found.push(d); continue; }
        if d.is_dir() { for e in std::fs::read_dir(&d)? { let p = e?.path(); if p.is_dir() && p.file_name().is_some_and(|n| n != "prepared") { stack.push(p); } } }
    }
    found.sort();
    Ok(found)
}

/// The status a record has without a scorecard: every started run is counted.
fn derived_status(finish: &Option<Value>) -> &'static str {
    match finish.as_ref().map(|f| f["outcome"].as_str().unwrap_or("fail")) {
        None => "unfinished",
        Some("completed") => "unscored",
        Some("timeout") => "timeout",
        Some("crash") => "crash",
        Some("blocked") => "blocked",
        Some(_) => "fail",
    }
}

/// Per brief and column, from the runner's records under `dirs`. A record with
/// a start counts whether or not it was finished or scored: a run that timed
/// out or crashed before any export is `timeout`, `crash` or `unfinished`, not
/// absent. Every brief gets a row, run or not. `readiness` records are listed
/// apart and never counted.
pub fn ledger(repo: &Path, dirs: &[PathBuf], across_revisions: bool) -> Result<Value> {
    let briefs = read_json(&bench(repo).join("briefs.json"))?;
    let rules = read_json(&bench(repo).join("rules.json"))?;
    let mut cards: Vec<Value> = vec![];
    let mut rejected: Vec<Value> = vec![];
    let mut excluded: Vec<Value> = vec![];
    for r in records(dirs)? {
        let start = read_json(&r.join("start.json"))?;
        let finish = if r.join("finish.json").is_file() { Some(read_json(&r.join("finish.json"))?) } else { None };
        let name = r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if start["kind"] == "readiness" { excluded.push(json!({"record": name, "brief": start["brief"], "why": "readiness smoke, never counted"})); continue; }
        if start["agent"]["model"] != rules["agent"]["model"] || start["agent"]["effort"] != rules["agent"]["effort"] {
            rejected.push(json!({"record": name, "brief": start["brief"], "problems": [format!("agent {} / {} is not the frozen series agent", start["agent"]["model"], start["agent"]["effort"])]}));
            continue;
        }
        // A scorecard counts only if it was made after the finish it describes.
        let scored = if r.join("score.json").is_file() { Some(read_json(&r.join("score.json"))?) } else { None };
        let fresh = scored.as_ref().filter(|c| c["runner"]["finishedAt"] == finish.as_ref().map(|f| f["finished_at"].clone()).unwrap_or(Value::Null));
        let card = match fresh {
            Some(c) => c.clone(),
            None => json!({"brief": start["brief"], "kind": start["kind"], "engineRevision": start["engine"]["revision"], "status": derived_status(&finish),
                "problems": [], "derived": "no current scorecard: status read from the runner's records"}),
        };
        let mut card = card;
        // Recheck runner-collected evidence even when a previous scorecard exists.
        match verified_report_bytes(&r, finish.as_ref()) {
            Ok(bytes) => {
                let report = parse_report(bytes.as_deref()).unwrap_or(Value::Null);
                card["recorded"]["runRecord"]["assisted_with"] = json!(assistance(&report, finish.as_ref()));
            }
            Err(e) => {
                card["status"] = json!("invalid_record");
                card["problems"] = json!([format!("invalid collected self-report record: {e:#}")]);
                // The runner-owned binary flag still proves assistance; an
                // unverified note or stale scorecard cannot establish it.
                card["recorded"]["runRecord"]["assisted_with"] = json!(assistance(&Value::Null, finish.as_ref()));
            }
        }
        card["record"] = json!(name);
        card["startedAt"] = start["started_at"].clone();
        cards.push(card);
    }
    // One unassisted first attempt per brief: the earliest start keeps
    // the slot even if its collected record cannot be verified.
    cards.sort_by(|a, b| a["startedAt"].as_str().cmp(&b["startedAt"].as_str()));
    let mut seen_first = std::collections::HashSet::new();
    let mut kept: Vec<Value> = vec![];
    for c in cards {
        let first_kind = c["kind"].as_str().unwrap_or("first") == "first";
        let assisted = c["recorded"]["runRecord"]["assisted_with"].as_array().is_some_and(|a| !a.is_empty());
        if first_kind && !assisted {
            let b = c["brief"].as_str().unwrap_or("").to_owned();
            if !seen_first.insert(b) && c["status"] != "invalid_record" {
                rejected.push(json!({"record": c["record"], "brief": c["brief"], "problems": ["a second first run for this brief: only the earliest is the unassisted first result"]}));
                continue;
            }
        }
        kept.push(c);
    }
    let cards = kept;
    let revisions: Vec<String> = { let mut r: Vec<String> = cards.iter().map(|c| c["engineRevision"].as_str().unwrap_or("unrecorded").to_owned()).collect(); r.sort(); r.dedup(); r };
    if revisions.len() > 1 && !across_revisions {
        bail!("runs span engine revisions {revisions:?}; a comparison across revisions is a different series (pass --across-revisions to list them side by side)");
    }
    // Keep unverifiable starts visible outside the valid result categories.
    let column = |c: &Value| -> &'static str {
        if c["status"] == "invalid_record" { return "invalid_record"; }
        let assisted = c["recorded"]["runRecord"]["assisted_with"].as_array().is_some_and(|a| !a.is_empty());
        match c["kind"].as_str().unwrap_or("first") {
            "corrected" => "corrected",
            "regression" => "regression",
            "assisted" => "assisted",
            _ if assisted => "assisted",
            _ => "first",
        }
    };
    let mut rows = vec![];
    let mut totals: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    for b in briefs["briefs"].as_array().into_iter().flatten() {
        let id = b["id"].as_str().unwrap_or("?");
        let mut row = json!({"brief": id, "challenge": b["challenge"]});
        for col in ["first", "assisted", "corrected", "regression", "invalid_record"] {
            let mine: Vec<&Value> = cards.iter().filter(|c| c["brief"] == id && column(c) == col).collect();
            let status = if mine.is_empty() { "not_run".to_owned() } else { mine.iter().map(|c| c["status"].as_str().unwrap_or("fail")).collect::<Vec<_>>().join("+") };
            row[col] = json!({"status": status, "runs": mine.len(), "records": mine.iter().map(|c| c["record"].clone()).collect::<Vec<_>>(),
                "blocked": mine.iter().flat_map(|c| c["recorded"]["runRecord"]["blocked_requirements"].as_array().cloned().unwrap_or_default()).collect::<Vec<_>>(),
                "unresolvedFindings": mine.iter().map(|c| c["recorded"]["auditFindings"].clone()).collect::<Vec<_>>()});
            if col == "invalid_record" {
                row[col]["problems"] = json!(mine.iter().map(|c| c["problems"].clone()).collect::<Vec<_>>());
            }
            for c in mine { *totals.entry(col).or_default().entry(c["status"].as_str().unwrap_or("fail").to_owned()).or_default() += 1; }
        }
        // Supported only by an unassisted first run that passed review.
        row["supported"] = json!(row["first"]["status"] == "pass");
        rows.push(row);
    }
    let summary: BTreeMap<&str, Value> = ["first", "assisted", "corrected", "regression", "invalid_record"].into_iter().map(|col| {
        let t = totals.get(col).cloned().unwrap_or_default();
        // Every started run is in the denominator; a run that never started is not.
        let started: usize = t.values().sum();
        let pass = t.get("pass").copied().unwrap_or(0);
        (col, json!({"started": started, "pass": pass, "fail": t.get("fail").copied().unwrap_or(0), "timeout": t.get("timeout").copied().unwrap_or(0),
            "crash": t.get("crash").copied().unwrap_or(0), "blocked": t.get("blocked").copied().unwrap_or(0), "unfinished": t.get("unfinished").copied().unwrap_or(0),
            "invalidRecord": t.get("invalid_record").copied().unwrap_or(0), "unscored": t.get("unscored").copied().unwrap_or(0), "pendingReview": t.get("pending_review").copied().unwrap_or(0),
            "rate": if started > 0 { json!(round_dp(pass as f64 / started as f64, 4)) } else { Value::Null }}))
    }).collect();
    Ok(json!({"format": "globberator.benchmark-ledger", "version": 2, "revisions": revisions, "rejected": rejected, "excluded": excluded, "rows": rows, "summary": summary,
        "note": "The first column is the unassisted first run scored before feedback, one per brief. Assisted, corrected and regression runs never replace it. A started run without an export or scorecard is counted from the runner's records. A regression rerun is not a holdout."}))
}

/// Copy `rel` (file or directory) from the repository into `dst`, skipping `skip`.
fn copy_tree(src: &Path, dst: &Path, repo: &Path, skip: &[String]) -> Result<usize> {
    let rel = src.strip_prefix(repo).unwrap_or(src).to_string_lossy().replace('\\', "/");
    if skip.iter().any(|s| rel == *s || rel.starts_with(&format!("{s}/"))) { return Ok(0); }
    if src.is_dir() {
        let mut n = 0;
        for e in std::fs::read_dir(src)? { let p = e?.path(); n += copy_tree(&p, &dst.join(p.file_name().unwrap()), repo, skip)?; }
        Ok(n)
    } else {
        if let Some(d) = dst.parent() { std::fs::create_dir_all(d)?; }
        std::fs::copy(src, dst)?;
        Ok(1)
    }
}

/// SHA-256 over every file under `dir` (relative path and content hash, sorted).
fn tree_digest(dir: &Path) -> Result<(usize, String)> {
    let mut files: Vec<(String, String)> = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let p = e?.path();
            if p.is_dir() { stack.push(p); } else {
                files.push((p.strip_prefix(dir)?.to_string_lossy().replace('\\', "/"), sha256(&std::fs::read(&p)?)));
            }
        }
    }
    files.sort();
    let text: String = files.iter().map(|(f, h)| format!("{h}  {f}\n")).collect();
    Ok((files.len(), sha256(text.as_bytes())))
}

fn file_sha(p: &Path) -> Option<String> { std::fs::read(p).ok().map(|b| sha256(&b)) }

fn resolved_directory(path: &Path) -> Result<PathBuf> {
    use std::path::Component;
    let abs = std::path::absolute(path)?;
    let mut resolved = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::ParentDir => { resolved.pop(); }
            Component::CurDir => {}
            _ => {
                resolved.push(c.as_os_str());
                match resolved.symlink_metadata() {
                    Ok(_) if resolved.is_absolute() => resolved = resolved.canonicalize()?,
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e).with_context(|| format!("resolving {}", resolved.display())),
                }
            }
        }
    }
    Ok(resolved)
}

/// Prepare one pack per brief for the agent, and the runner's expectations for
/// it. The pack (`out/BRIEF`) is the agent's sandbox: the allowed context only,
/// the brief, the instructions, the engine binary and a self-report to fill in.
/// What the runner expects of it (revision, binary digest, library lock, context
/// digest) goes to `runner/prepared/BRIEF.json`, which the agent never sees.
/// Nothing generated is committed.
pub fn prepare(repo: &Path, out: &Path, runner: &Path, ids: Option<Vec<String>>, revision: &str, engine: Option<&str>) -> Result<Value> {
    let v = validate(repo)?;
    ensure!(v["ok"] == true, "the frozen series does not validate: {}", v["errors"]);
    let rules = read_json(&bench(repo).join("rules.json"))?;
    let runner_cfg = read_json(&bench(repo).join("runner.json"))?;
    let briefs = read_json(&bench(repo).join("briefs.json"))?;
    let series = read_json(&bench(repo).join("lock.json"))?["series"].clone();
    let chosen: Vec<&Value> = briefs["briefs"].as_array().into_iter().flatten().filter(|b| ids.as_ref().is_none_or(|i| i.iter().any(|x| b["id"] == x.as_str()))).collect();
    ensure!(!chosen.is_empty(), "no brief matches {ids:?}");
    let skip: Vec<String> = runner_cfg["context"]["exclude"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    let library = sha256(&std::fs::read(repo.join("rust/library/LOCK.json")).context("rust/library/LOCK.json")?);
    let (out_c, runner_c) = (resolved_directory(out)?, resolved_directory(runner)?);
    ensure!(!runner_c.starts_with(&out_c) && !out_c.starts_with(&runner_c), "the runner directory must be outside the packs: {} and {} overlap", runner.display(), out.display());
    let mut made = vec![];
    for b in chosen {
        let id = b["id"].as_str().unwrap();
        let run = out.join(id);
        ensure!(!run.exists(), "{} exists; prepare writes a fresh folder", run.display());
        let ws = run.join("workspace");
        for inc in runner_cfg["context"]["include"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let src = repo.join(inc);
            if src.exists() { copy_tree(&src, &ws.join(inc), repo, &skip)?; }
        }
        std::fs::create_dir_all(run.join("delivery"))?;
        let engine_sha = match engine {
            Some(bin) => {
                std::fs::create_dir_all(run.join("bin"))?;
                std::fs::copy(bin, run.join("bin/globberator")).with_context(|| format!("engine binary {bin}"))?;
                file_sha(&run.join("bin/globberator"))
            }
            None => None,
        };
        // The brief: this one only, with its references.
        std::fs::write(ws.join("BRIEF.json"), crate::jsfmt::pretty(&json!({"brief": b["brief"], "id": id, "required_features": b["required_features"],
            "actions": b["actions"], "cameras": b["cameras"], "scale": b["scale"], "references": b["references"], "acceptance": b["acceptance"]})) + "\n")?;
        let instructions = runner_cfg["instructions"].as_str().unwrap_or("").replace("{BRIEF_ID}", id)
            .replace("{WALL_CLOCK}", &rules["limits"]["wall_clock_minutes"].to_string());
        std::fs::write(run.join("INSTRUCTIONS.md"), instructions + "\n")?;
        std::fs::write(run.join("run.json"), crate::jsfmt::pretty(&json!({"format": "globberator.benchmark-self-report", "version": 1, "brief": id,
            "assisted_with": [], "blocked_requirements": [], "unsupported_controls": [], "external_interventions": [], "feedback_before_first_score": false,
            "tool_calls": null, "peak_memory_mb": null, "build_minutes": null, "review_minutes": null,
            "first_geometry_choice": {"choice": null, "reason": null},
            "note": "The agent's own account. The runner owns the outcome, the agent, the engine and library, and the elapsed time; edits here change none of them."})) + "\n")?;
        let (files, digest) = tree_digest(&ws)?;
        let prepared = json!({"format": "globberator.benchmark-prepared", "version": 1, "series": series, "brief": id, "pack": run.canonicalize()?.display().to_string(),
            "engine": {"revision": revision, "binary_sha256": engine_sha, "digest": env!("GB_ENGINE_DIGEST")}, "library_lock": library, "context": {"files": files, "sha256": digest}});
        std::fs::create_dir_all(runner.join("prepared"))?;
        std::fs::write(runner.join("prepared").join(format!("{id}.json")), crate::jsfmt::pretty(&prepared) + "\n")?;
        made.push(json!({"brief": id, "pack": run.display().to_string(), "contextFiles": files,
            "launch": {"workingDirectory": run.display().to_string(), "read": ["INSTRUCTIONS.md", "workspace/BRIEF.json", "workspace/AGENTS.md"], "engine": "./bin/globberator",
                "tools": rules["tools"]["allowed"], "start": format!("globberator benchmark start --runner {} --pack {} --kind first --model MODEL --effort EFFORT --hardware NAME", runner.display(), run.display()),
                "finish": format!("globberator benchmark finish --runner {} --record RECORD --outcome completed|timeout|crash|blocked", runner.display())}}));
    }
    let manifest = json!({"format": "globberator.benchmark-handoff", "version": 2, "series": series,
        "agent": rules["agent"], "engineRevision": revision, "engineDigest": env!("GB_ENGINE_DIGEST"), "libraryLock": library,
        "limits": rules["limits"], "expectedArtifacts": runner_cfg["expected_artifacts"], "runnerDirectory": runner.display().to_string(), "runs": made});
    std::fs::create_dir_all(out)?;
    std::fs::write(runner.join("handoff.json"), crate::jsfmt::pretty(&manifest) + "\n")?;
    Ok(manifest)
}

const KINDS: [&str; 5] = ["first", "assisted", "corrected", "regression", "readiness"];

/// Record the start of a run, from the runner's side. `model` and `effort` are
/// what the runner's harness reports it launched; the record keeps them even
/// when they are not the frozen agent, and such a run is never counted. The
/// engine binary and the context in the pack must still be the prepared ones.
pub fn start(repo: &Path, runner: &Path, pack: &Path, kind: &str, model: &str, effort: &str, hardware: Option<&str>) -> Result<Value> {
    let v = validate(repo)?;
    ensure!(v["ok"] == true, "the frozen series does not validate: {}", v["errors"]);
    ensure!(KINDS.contains(&kind), "kind is one of {KINDS:?}");
    let rules = read_json(&bench(repo).join("rules.json"))?;
    let brief_id = read_json(&pack.join("workspace/BRIEF.json")).context("the pack has no workspace/BRIEF.json")?["id"].as_str().context("BRIEF.json id")?.to_owned();
    let prepared = read_json(&runner.join("prepared").join(format!("{brief_id}.json"))).with_context(|| format!("{} has no prepared/{brief_id}.json: run `benchmark prepare --runner` first", runner.display()))?;
    ensure!(prepared["series"] == read_json(&bench(repo).join("lock.json"))?["series"], "the pack was prepared for series {}", prepared["series"]);
    ensure!(Path::new(prepared["pack"].as_str().unwrap_or("")) == pack.canonicalize()?.as_path(), "{} is not the pack prepared for {brief_id} ({})", pack.display(), prepared["pack"]);
    ensure!(std::fs::read_dir(pack.join("delivery"))?.next().transpose()?.is_none(), "the pack delivery directory is not empty; prepare a fresh pack");
    let bin = file_sha(&pack.join("bin/globberator"));
    ensure!(bin == prepared["engine"]["binary_sha256"].as_str().map(String::from), "the engine binary in the pack is not the prepared one");
    let (files, digest) = tree_digest(&pack.join("workspace"))?;
    ensure!(digest == prepared["context"]["sha256"].as_str().unwrap_or(""), "the pack's workspace ({files} files) differs from the prepared context");
    let agent_ok = model == rules["agent"]["model"] && effort == rules["agent"]["effort"];
    let mut n = 1;
    let mut earlier_first = false;
    if let Ok(rd) = std::fs::read_dir(runner.join("runs")) {
        for e in rd.flatten() {
            let Ok(s) = read_json(&e.path().join("start.json")) else { continue };
            ensure!(s["pack"] != prepared["pack"], "the pack was already started; prepare a fresh pack");
            if s["brief"] == brief_id.as_str() { n += 1; }
            if s["brief"] == brief_id.as_str() && s["kind"] == "first" && s["agent"]["model"] == rules["agent"]["model"] && s["agent"]["effort"] == rules["agent"]["effort"] { earlier_first = true; }
        }
    }
    ensure!(!(kind == "first" && agent_ok && earlier_first), "{brief_id} already has its first run: a rerun is assisted, corrected or regression, never a second first");
    let name = format!("{brief_id}-{kind}-{n}");
    let dir = runner.join("runs").join(&name);
    ensure!(!dir.exists(), "{} exists", dir.display());
    std::fs::create_dir_all(&dir)?;
    let start = json!({"format": "globberator.benchmark-start", "version": 1, "brief": brief_id, "kind": kind, "series": prepared["series"], "started_at": rfc3339(now_secs()),
        "agent": {"model": model, "effort": effort, "matches_series": agent_ok}, "engine": prepared["engine"], "library_lock": prepared["library_lock"], "hardware": hardware,
        "limits": rules["limits"], "pack": prepared["pack"], "context": prepared["context"]});
    std::fs::write(dir.join("start.json"), crate::jsfmt::pretty(&start) + "\n")?;
    Ok(json!({"record": dir.display().to_string(), "name": name, "start": start}))
}

/// Record the end of a run and collect what the agent left. The outcome is the
/// runner's: a run that took longer than the wall-clock limit is a timeout
/// whatever was claimed. The export, recipe and self-report are copied into the
/// record and hashed, and the engine binary is checked against its start digest.
pub fn finish(runner: &Path, record: &str, claimed: &str, exit_code: Option<i64>, note: Option<&str>) -> Result<Value> {
    ensure!(["completed", "timeout", "crash", "blocked"].contains(&claimed), "outcome is completed, timeout, crash or blocked");
    let dir = if Path::new(record).is_dir() { PathBuf::from(record) } else { runner.join("runs").join(record) };
    let start = read_json(&dir.join("start.json")).with_context(|| format!("{} has no start.json", dir.display()))?;
    ensure!(!dir.join("finish.json").exists(), "{} is already finished", dir.display());
    let started = parse_rfc3339(start["started_at"].as_str().unwrap_or(""))?;
    let now = now_secs();
    let elapsed = round_dp((now - started) as f64 / 60.0, 2);
    let limit = num(&start["limits"]["wall_clock_minutes"]);
    let outcome = if claimed == "completed" && limit > 0. && elapsed > limit { "timeout" } else { claimed };
    let pack = PathBuf::from(start["pack"].as_str().context("start.json pack")?);
    let bin = file_sha(&pack.join("bin/globberator"));
    let changed = bin.as_deref() != start["engine"]["binary_sha256"].as_str();
    std::fs::create_dir_all(dir.join("delivery"))?;
    let mut delivery = json!({});
    for (src, dst, key) in [("delivery/creature.glb", "delivery/creature.glb", "glb_sha256"), ("delivery/recipe.json", "delivery/recipe.json", "recipe_sha256"), ("run.json", "self_report.json", "self_report_sha256")] {
        if pack.join(src).is_file() {
            std::fs::copy(pack.join(src), dir.join(dst))?;
            delivery[key] = json!(file_sha(&dir.join(dst)));
        }
    }
    let f = json!({"format": "globberator.benchmark-finish", "version": 1, "finished_at": rfc3339(now), "elapsed_minutes": elapsed, "wall_clock_limit_minutes": limit,
        "claimed_outcome": claimed, "outcome": outcome, "exit_code": exit_code, "note": note, "engine_binary_changed": changed, "engine_binary_sha256": bin, "delivery": delivery});
    std::fs::write(dir.join("finish.json"), crate::jsfmt::pretty(&f) + "\n")?;
    Ok(json!({"record": dir.display().to_string(), "finish": f}))
}

pub fn command(a: &crate::cmd::Args) -> Result<Value> {
    let sub = a.pos.first().map(String::as_str).unwrap_or("");
    let repo = || repo_root(a.get("repo"));
    match sub {
        "validate" => { let v = validate(&repo()?)?; if v["ok"] != true { bail!("{v}"); } Ok(v) }
        "lock" => lock(&repo()?, a.get("series").context("benchmark lock --series NAME")?),
        "score" => {
            ensure!(a.pos.len() == 2, "benchmark score RECORD_DIR [--repo DIR] [--no-render]");
            score(Path::new(&a.pos[1]), &repo()?, !a.flag("no-render"))
        }
        "ledger" => {
            ensure!(a.pos.len() >= 2, "benchmark ledger RUNNER_DIR... [--across-revisions] [--out FILE]");
            let l = ledger(&repo()?, &a.pos[1..].iter().map(PathBuf::from).collect::<Vec<_>>(), a.flag("across-revisions"))?;
            if let Some(o) = a.get("out") { std::fs::write(o, crate::jsfmt::pretty(&l) + "\n")?; }
            Ok(l)
        }
        "prepare" => prepare(&repo()?, Path::new(a.get("out").context("benchmark prepare --out PACKS --runner DIR --revision SHA [--brief a,b] [--engine BIN]")?),
            Path::new(a.get("runner").context("--runner DIR: the runner's own directory, outside the packs")?),
            a.list("brief"), a.get("revision").context("--revision SHA: the exact engine revision the runs use")?, a.get("engine")),
        "start" => start(&repo()?, Path::new(a.get("runner").context("benchmark start --runner DIR --pack PACK --kind K --model M --effort E [--hardware H]")?),
            Path::new(a.get("pack").context("--pack PACK")?), a.get("kind").unwrap_or("first"), a.get("model").context("--model: what the runner launched")?,
            a.get("effort").context("--effort: what the runner launched")?, a.get("hardware")),
        "finish" => finish(Path::new(a.get("runner").context("benchmark finish --runner DIR --record NAME --outcome O [--exit-code N] [--note TEXT]")?),
            a.get("record").context("--record NAME or PATH")?, a.get("outcome").context("--outcome completed|timeout|crash|blocked")?,
            a.get("exit-code").and_then(|c| c.parse().ok()), a.get("note")),
        _ => bail!("benchmark validate|lock|prepare|start|finish|score|ledger ..."),
    }
}
