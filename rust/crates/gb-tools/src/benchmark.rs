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

/// Ground contacts: surface regions within `threshold` of the floor, merged
/// into feet. A region is a connected set of triangles whose three corners are
/// all that low, with coincident vertices (UV and normal splits) welded first.
/// An arched paw touches as a heel and a toe at that threshold, so regions
/// whose nearest vertices are within `merge` on the ground plane are one foot.
pub fn ground_regions(scene: &Scene, threshold: f64, merge: f64) -> Vec<Value> {
    let q = |p: &[f32]| [0, 1, 2].map(|k| (p[k] as f64 / 1e-5).round() as i64);
    let mut ids: HashMap<[i64; 3], usize> = HashMap::new();
    let mut pos: Vec<[f64; 3]> = vec![];
    let mut tris: Vec<[usize; 3]> = vec![];
    for m in &scene.meshes {
        let map: Vec<usize> = m.positions.chunks_exact(3).map(|p| {
            let n = ids.len();
            *ids.entry(q(p)).or_insert_with(|| { pos.push([p[0] as f64, p[1] as f64, p[2] as f64]); n })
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
    let mut out: Vec<Value> = regions.iter().map(|g| {
        let n = g.len() as f64;
        let c = g.iter().fold([0.; 3], |a, &v| [a[0] + pos[v][0] / n, a[1] + pos[v][1] / n, a[2] + pos[v][2] / n]);
        json!({"vertices": g.len(), "centroid": c.map(|x| round_dp(x, 4)), "lowestY": round_dp(g.iter().map(|&v| pos[v][1]).fold(f64::INFINITY, f64::min), 5)})
    }).collect();
    out.sort_by(|a, b| a["centroid"][2].as_f64().unwrap().total_cmp(&b["centroid"][2].as_f64().unwrap()).then(a["centroid"][0].as_f64().unwrap().total_cmp(&b["centroid"][0].as_f64().unwrap())));
    out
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

/// Score one run folder. `run/delivery/creature.glb` is the delivered export;
/// `run/run.json` is the runner's record; `run/review.json` the independent
/// reviewer's. Nothing here reads a recipe except to name audit chains.
pub fn score(run: &Path, repo: &Path, render: bool) -> Result<Value> {
    let rules = read_json(&bench(repo).join("rules.json"))?;
    let record = read_json(&run.join("run.json")).context("run.json is the runner's record of the run")?;
    let id = record["brief"].as_str().context("run.json brief")?.to_owned();
    let b = brief(repo, &id)?;
    let mut problems: Vec<String> = vec![];
    // The series is the frozen agent; a different one is not scored into it.
    let agent_ok = record["agent"]["model"] == rules["agent"]["model"] && record["agent"]["effort"] == rules["agent"]["effort"];
    if !agent_ok { problems.push(format!("agent {} / {} is not the frozen {} / {}", record["agent"]["model"], record["agent"]["effort"], rules["agent"]["model"], rules["agent"]["effort"])); }
    let outcome = record["outcome"].as_str().unwrap_or("completed").to_owned();
    let glb_path = run.join("delivery/creature.glb");
    let actions: Vec<&str> = b["actions"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut card = json!({"format": "globberator.benchmark-score", "version": 1, "brief": id, "outcome": outcome, "kind": record["kind"],
        "engineRevision": record["engine_revision"], "libraryLock": record["library_lock"], "problems": problems});
    // A run that did not finish, or delivered nothing, is a fail in the denominator.
    if outcome != "completed" || !glb_path.is_file() {
        let status = if !agent_ok { "invalid_series" } else { match outcome.as_str() { "timeout" => "timeout", "crash" => "crash", "blocked" => "blocked", "not_run" => "not_run", _ => "fail" } };
        card["status"] = json!(status);
        card["automatic"] = json!({"pass": false, "reason": if glb_path.is_file() { format!("run outcome {outcome}") } else { "no delivery/creature.glb".to_owned() }});
        card["review"] = json!({"state": "not_applicable"});
        std::fs::write(run.join("score.json"), crate::jsfmt::pretty(&card) + "\n")?;
        return Ok(card);
    }
    let bytes = std::fs::read(&glb_path)?;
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
                Some(clip) => {
                    let s = glb.scene(0, Some(&clip), 0., false)?;
                    let (clo, chi) = s.bounds();
                    let len = (chi[2] - clo[2]).max(1e-9);
                    let threshold = 0.01 * len;
                    let regions = ground_regions(&s, threshold, 0.05 * len);
                    // Recorded, not gated: the literal frame depends on the gait's phase there.
                    let d = glb.animation_duration(&clip).unwrap_or(0.);
                    let counts: Vec<usize> = (0..16).filter_map(|k| glb.scene(0, Some(&clip), d * k as f64 / 16., false).ok())
                        .map(|sc| ground_regions(&sc, threshold, 0.05 * len).len()).collect();
                    let at_rest = ground_regions(&rest, 0.01 * length.max(1e-9), 0.05 * length).len();
                    (regions.len() as f64, json!({"clip": clip, "frame": 0, "floor": "y = 0 of the exported scene", "threshold": round_dp(threshold, 5),
                        "bodyLength": round_dp(len, 5), "mergeWithin": round_dp(0.05 * len, 5), "regions": regions,
                        "recordedNotGated": {"atRest": at_rest, "overCycle": {"min": counts.iter().min(), "max": counts.iter().max(), "samples": counts.len()}}}), true)
                }
                None => (f64::NAN, json!({"reason": "the brief's locomotion clip is not in the GLB"}), false),
            },
            other => (f64::NAN, json!({"reason": format!("no scorer for {other}")}), false),
        };
        let pass = evaluated && within(value, &range, tol);
        all_pass &= pass;
        measurements.push(json!({"id": m, "measure": a["measure"], "range": range, "tolerance": tol, "value": if value.is_finite() { json!(round_dp(value, 5)) } else { Value::Null },
            "evaluated": evaluated, "pass": pass, "detail": detail}));
    }
    // Required actions: each a clip that decodes and plays.
    let names = glb.animation_names();
    let mut clips = vec![];
    for act in &actions {
        let present = names.iter().any(|n| n == act);
        let p = if present { playback(&glb, act) } else { json!({"plays": false, "reason": "no such clip"}) };
        let pass = present && p["plays"] == true;
        all_pass &= pass;
        clips.push(json!({"action": act, "present": present, "pass": pass, "playback": p}));
    }
    // Recorded, not gated: findings the independent audit raises on the export.
    let recipe = ["recipe.json", "delivery/recipe.json"].iter().map(|r| run.join(r)).find(|p| p.is_file())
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
    let automatic = json!({"pass": all_pass, "measurements": measurements, "actions": clips});
    let status = if !agent_ok { "invalid_series" } else if !all_pass { "fail" } else {
        match review["state"].as_str() { Some("passed") => "pass", Some("failed") => "fail", _ => "pending_review" }
    };
    let run_record: serde_json::Map<String, Value> = ["kind", "attempts", "wall_clock_minutes", "build_minutes", "review_minutes", "tool_calls", "peak_memory_mb",
        "assisted_with", "feedback_before_first_score", "external_interventions", "unsupported_controls", "blocked_requirements", "first_geometry_choice", "hardware"]
        .iter().map(|k| (k.to_string(), record[*k].clone())).collect();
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

/// Per brief and column, from the scorecards under `dirs` (each a run folder or
/// a folder of run folders). Every brief gets a row, run or not.
pub fn ledger(repo: &Path, dirs: &[PathBuf], across_revisions: bool) -> Result<Value> {
    let briefs = read_json(&bench(repo).join("briefs.json"))?;
    let mut cards: Vec<Value> = vec![];
    let mut stack: Vec<PathBuf> = dirs.to_vec();
    while let Some(d) = stack.pop() {
        if d.join("score.json").is_file() { cards.push(read_json(&d.join("score.json"))?); continue; }
        if d.is_dir() { for e in std::fs::read_dir(&d)? { let p = e?.path(); if p.is_dir() { stack.push(p); } } }
    }
    // A run of any other agent or effort is not part of the series: listed, never counted.
    let (rejected, cards): (Vec<Value>, Vec<Value>) = cards.into_iter().partition(|c| c["status"] == "invalid_series");
    let revisions: Vec<String> = { let mut r: Vec<String> = cards.iter().map(|c| c["engineRevision"].as_str().unwrap_or("unrecorded").to_owned()).collect(); r.sort(); r.dedup(); r };
    if revisions.len() > 1 && !across_revisions {
        bail!("runs span engine revisions {revisions:?}; a comparison across revisions is a different series (pass --across-revisions to list them side by side)");
    }
    // Column: first (unassisted first run), assisted, corrected, regression.
    let column = |c: &Value| -> &'static str {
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
        for col in ["first", "assisted", "corrected", "regression"] {
            let mine: Vec<&Value> = cards.iter().filter(|c| c["brief"] == id && column(c) == col).collect();
            let status = if mine.is_empty() { "not_run".to_owned() } else { mine.iter().map(|c| c["status"].as_str().unwrap_or("fail")).collect::<Vec<_>>().join("+") };
            row[col] = json!({"status": status, "runs": mine.len(),
                "blocked": mine.iter().flat_map(|c| c["recorded"]["runRecord"]["blocked_requirements"].as_array().cloned().unwrap_or_default()).collect::<Vec<_>>(),
                "unresolvedFindings": mine.iter().map(|c| c["recorded"]["auditFindings"].clone()).collect::<Vec<_>>()});
            for c in mine { *totals.entry(col).or_default().entry(c["status"].as_str().unwrap_or("fail").to_owned()).or_default() += 1; }
        }
        // Supported only by an unassisted first run that passed review.
        row["supported"] = json!(row["first"]["status"] == "pass");
        rows.push(row);
    }
    let summary: BTreeMap<&str, Value> = ["first", "assisted", "corrected", "regression"].into_iter().map(|col| {
        let t = totals.get(col).cloned().unwrap_or_default();
        // Every started run is in the denominator; a run that never started is not.
        let started: usize = t.iter().filter(|(k, _)| k.as_str() != "not_run").map(|(_, n)| n).sum();
        let pass = t.get("pass").copied().unwrap_or(0);
        (col, json!({"started": started, "pass": pass, "fail": t.get("fail").copied().unwrap_or(0), "timeout": t.get("timeout").copied().unwrap_or(0),
            "crash": t.get("crash").copied().unwrap_or(0), "blocked": t.get("blocked").copied().unwrap_or(0),
            "pendingReview": t.get("pending_review").copied().unwrap_or(0), "rate": if started > 0 { json!(round_dp(pass as f64 / started as f64, 4)) } else { Value::Null }}))
    }).collect();
    Ok(json!({"format": "globberator.benchmark-ledger", "version": 1, "revisions": revisions, "rejected": rejected.iter().map(|c| json!({"brief": c["brief"], "problems": c["problems"]})).collect::<Vec<_>>(), "rows": rows, "summary": summary,
        "note": "The first column is the unassisted first run scored before feedback. Assisted, corrected and regression runs never replace it. A regression rerun is not a holdout."}))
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

/// Prepare one run folder per brief: the allowed context only, the brief, a run
/// record to fill in, and the instructions. Nothing generated is committed.
pub fn prepare(repo: &Path, out: &Path, ids: Option<Vec<String>>, revision: &str, engine: Option<&str>) -> Result<Value> {
    let v = validate(repo)?;
    ensure!(v["ok"] == true, "the frozen series does not validate: {}", v["errors"]);
    let rules = read_json(&bench(repo).join("rules.json"))?;
    let runner = read_json(&bench(repo).join("runner.json"))?;
    let briefs = read_json(&bench(repo).join("briefs.json"))?;
    let chosen: Vec<&Value> = briefs["briefs"].as_array().into_iter().flatten().filter(|b| ids.as_ref().is_none_or(|i| i.iter().any(|x| b["id"] == x.as_str()))).collect();
    ensure!(!chosen.is_empty(), "no brief matches {ids:?}");
    let skip: Vec<String> = runner["context"]["exclude"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    let library = sha256(&std::fs::read(repo.join("rust/library/LOCK.json")).context("rust/library/LOCK.json")?);
    let mut made = vec![];
    for b in chosen {
        let id = b["id"].as_str().unwrap();
        let run = out.join(id);
        ensure!(!run.exists(), "{} exists; prepare writes a fresh folder", run.display());
        let ws = run.join("workspace");
        let mut files = 0;
        for inc in runner["context"]["include"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let src = repo.join(inc);
            if src.exists() { files += copy_tree(&src, &ws.join(inc), repo, &skip)?; }
        }
        // The brief: this one only, with its references.
        std::fs::create_dir_all(run.join("delivery"))?;
        let engine_sha = match engine {
            Some(bin) => {
                std::fs::create_dir_all(run.join("bin"))?;
                std::fs::copy(bin, run.join("bin/globberator")).with_context(|| format!("engine binary {bin}"))?;
                Some(sha256(&std::fs::read(bin)?))
            }
            None => None,
        };
        std::fs::write(ws.join("BRIEF.json"), crate::jsfmt::pretty(&json!({"brief": b["brief"], "id": id, "required_features": b["required_features"],
            "actions": b["actions"], "cameras": b["cameras"], "scale": b["scale"], "references": b["references"], "acceptance": b["acceptance"]})) + "\n")?;
        let instructions = runner["instructions"].as_str().unwrap_or("").replace("{BRIEF_ID}", id)
            .replace("{WALL_CLOCK}", &rules["limits"]["wall_clock_minutes"].to_string());
        std::fs::write(run.join("INSTRUCTIONS.md"), instructions + "\n")?;
        std::fs::write(run.join("run.json"), crate::jsfmt::pretty(&json!({"format": "globberator.benchmark-run", "version": 1, "brief": id, "kind": "first",
            "outcome": "completed", "agent": {"model": rules["agent"]["model"], "effort": rules["agent"]["effort"]},
            "engine_revision": revision, "engine_digest": env!("GB_ENGINE_DIGEST"), "library_lock": library, "engine_binary_sha256": engine_sha,
            "hardware": null, "attempts": 1, "wall_clock_minutes": null, "build_minutes": null, "review_minutes": null, "tool_calls": null, "peak_memory_mb": null,
            "assisted_with": [], "feedback_before_first_score": false, "external_interventions": [], "unsupported_controls": [], "blocked_requirements": [],
            "first_geometry_choice": {"choice": null, "reason": null},
            "note": "The runner fills the null fields. outcome is completed, timeout, crash or blocked. A started run is never removed."})) + "\n")?;
        made.push(json!({"brief": id, "run": run.display().to_string(), "contextFiles": files}));
    }
    let manifest = json!({"format": "globberator.benchmark-handoff", "version": 1, "series": read_json(&bench(repo).join("lock.json"))?["series"],
        "agent": rules["agent"], "engineRevision": revision, "engineDigest": env!("GB_ENGINE_DIGEST"), "libraryLock": library,
        "limits": rules["limits"], "expectedArtifacts": runner["expected_artifacts"], "runs": made});
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("handoff.json"), crate::jsfmt::pretty(&manifest) + "\n")?;
    Ok(manifest)
}

pub fn command(a: &crate::cmd::Args) -> Result<Value> {
    let sub = a.pos.first().map(String::as_str).unwrap_or("");
    let repo = || repo_root(a.get("repo"));
    match sub {
        "validate" => { let v = validate(&repo()?)?; if v["ok"] != true { bail!("{v}"); } Ok(v) }
        "lock" => lock(&repo()?, a.get("series").context("benchmark lock --series NAME")?),
        "score" => {
            ensure!(a.pos.len() == 2, "benchmark score RUN_DIR [--repo DIR] [--no-render]");
            score(Path::new(&a.pos[1]), &repo()?, !a.flag("no-render"))
        }
        "ledger" => {
            ensure!(a.pos.len() >= 2, "benchmark ledger RUN_DIR... [--across-revisions] [--out FILE]");
            let l = ledger(&repo()?, &a.pos[1..].iter().map(PathBuf::from).collect::<Vec<_>>(), a.flag("across-revisions"))?;
            if let Some(o) = a.get("out") { std::fs::write(o, crate::jsfmt::pretty(&l) + "\n")?; }
            Ok(l)
        }
        "prepare" => prepare(&repo()?, Path::new(a.get("out").context("benchmark prepare --out DIR --revision SHA [--brief a,b] [--engine BIN]")?),
            a.list("brief"), a.get("revision").context("--revision SHA: the exact engine revision the runs use")?, a.get("engine")),
        _ => bail!("benchmark validate|lock|score|ledger|prepare ..."),
    }
}
