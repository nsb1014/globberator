//! Iteration workflow: numbered candidates, each with its recipe, renders,
//! report and a note on what changed and why. `accept` promotes one;
//! `reject` rolls back to the last accepted; `finish` builds the deliverable,
//! runs the gates and renders the MP4 + contact sheet for the human gate.
use crate::render::{render_one, render_video, render_views, RenderArgs, Source};
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::{json as j, Recipe};
use gb_render::{contact_sheet, Image};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn state_path(dir: &Path) -> PathBuf { dir.join("run.json") }
fn load(dir: &Path) -> Result<Value> {
    let p = state_path(dir);
    Ok(serde_json::from_str(&std::fs::read_to_string(&p).with_context(|| format!("{} (run `run init` first)", p.display()))?)?)
}
fn save(dir: &Path, v: &Value) -> Result<()> { std::fs::write(state_path(dir), crate::jsfmt::pretty(v) + "\n")?; Ok(()) }

/// `ratios`: optional JSON file {name: ratio} of spans measured on the reference
/// (same names as `proportions` in a candidate report).
pub fn init(dir: &Path, recipe: &Path, brief: Option<&str>, references: &[String], ratios: Option<&Path>) -> Result<Value> {
    init_project(dir,recipe,brief,references,ratios,&crate::project::folder(None)?,None)
}

pub fn init_project(dir: &Path, recipe: &Path, brief: Option<&str>, references: &[String], ratios: Option<&Path>, project: &Path, standard: Option<&str>) -> Result<Value> {
    if state_path(dir).exists() { bail!("{} already holds a run", dir.display()); }
    let standard = crate::project::selected(project, standard)?;
    std::fs::create_dir_all(dir.join("candidates"))?;
    let initial = Recipe::load(recipe)?;
    let mut refs = vec![];
    for (i, r) in references.iter().enumerate() {
        let src = Path::new(r);
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png");
        let dst = dir.join(format!("reference_{i}.{ext}"));
        std::fs::copy(src, &dst).with_context(|| format!("copy reference {r}"))?;
        refs.push(dst.display().to_string());
    }
    let ratios: Value = match ratios { Some(p) => serde_json::from_str(&std::fs::read_to_string(p).with_context(|| p.display().to_string())?)?, None => Value::Null };
    let state = json!({"anatomy":initial.get("anatomy"),"format": "globberator.run", "project": project, "standard": standard, "version": 1, "brief": brief, "references": refs, "referenceRatios": ratios, "start": recipe.display().to_string(), "candidates": [], "accepted": null});
    save(dir, &state)?;
    Ok(json!({"project":project,"standard":standard,"run": dir.display().to_string(), "references": refs, "next": "globberator run candidate DIR RECIPE.json --note \"what changed and why\""}))
}

/// Lock a reference manifest against the run's starting recipe: every
/// candidate is compared with the same transforms.
pub fn lock_references(dir: &Path, manifest: &Path) -> Result<Value> {
    let mut state = load(dir)?;
    ensure!(state["referenceLock"].is_null(), "this run already has locked references; start a new run to change them");
    let start = Recipe::load(Path::new(state["start"].as_str().context("run start")?))?;
    let asset = gb_rig::assemble(&start, &Default::default())?;
    let lock = crate::reference::lock(manifest, &crate::reference::Subject::from_asset(&asset, state["start"].as_str().unwrap_or("start")))?;
    let path = dir.join("reference.lock.json");
    std::fs::write(&path, crate::jsfmt::pretty(&lock) + "\n")?;
    state["referenceLock"] = json!(path.display().to_string());
    save(dir, &state)?;
    Ok(json!({"lock": path, "sources": lock["sources"], "findings": lock["findings"]}))
}

/// Heights of every contact marker bone over a clip, as a plot.
fn contact_plot(asset: &gb_rig::Asset, clip: &gb_motion::Clip, path: &Path) -> Result<Option<Value>> {
    // Each contact rides its limb's tip bone: name `LIMB.marker`.
    let bones: Vec<(usize, &str, gb_core::V3)> = asset.contacts.iter().filter_map(|(name, p)| {
        let key = name.split('.').next()?;
        let limb = &asset.layout.limbs.iter().find(|(k, _)| k == key)?.1;
        Some((*asset.bone_index.get(limb.bones.last()?)?, name.as_str(), *p))
    }).collect();
    if bones.is_empty() { return Ok(None); }
    let n = 64;
    let poses: Vec<_> = (0..=n).map(|k| gb_motion::pose_at(asset, Some(clip), clip.duration * k as f64 / n as f64)).collect();
    let series: Vec<Vec<f64>> = bones.iter().map(|&(b, _, p)| poses.iter().map(|(basis, pos)| {
        let d = gb_core::sub(p, asset.bones[b].rest);
        let m = &basis[b];
        pos[b][1] + m[1] * d[0] + m[4] * d[1] + m[7] * d[2]
    }).collect()).collect();
    let (lo, hi) = series.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &y| (a.min(y), b.max(y)));
    let (w, h, pad) = (720usize, 300usize, 30usize);
    let mut img = Image::new(w, h + 20 * bones.len().div_ceil(3), [255, 255, 255]);
    img.text(6, 4, &format!("{}: contact heights {:.4} to {:.4}", clip.name, lo, hi), 1, [30, 30, 30]);
    let span = (hi - lo).max(1e-6);
    let at = |k: usize, y: f64| ((pad + k * (w - 2 * pad) / n) as f64, pad as f64 + (1.0 - (y - lo) / span) * (h - 2 * pad) as f64);
    for (si, ys) in series.iter().enumerate() {
        let hsh = (si as u32 + 1).wrapping_mul(2654435761);
        let c = [(hsh >> 8) as u8 % 200, (hsh >> 16) as u8 % 200, (hsh >> 24) as u8 % 200];
        for k in 0..n {
            let (a, b) = (at(k, ys[k]), at(k + 1, ys[k + 1]));
            for t in 0..=20 { let f = t as f64 / 20.0; img.set((a.0 + (b.0 - a.0) * f) as usize, (a.1 + (b.1 - a.1) * f) as usize, c); }
        }
        img.fill(8 + (si % 3) * 236, h + 4 + 20 * (si / 3), 10, 10, c);
        img.text(22 + (si % 3) * 236, h + 4 + 20 * (si / 3), bones[si].1, 1, [30, 30, 30]);
    }
    img.save(path)?;
    Ok(Some(json!({"clip": clip.name, "plot": path, "contacts": bones.iter().map(|b| b.1).collect::<Vec<_>>(), "range": [lo, hi]})))
}

/// Every finding of a candidate in one list: reference, sculpt, seams and
/// anatomy, each with severity, evidence, owner and a command to reproduce.
fn collect_findings(entry: &Value, reference: &Value, recipe: &str) -> Vec<Value> {
    let mut out: Vec<Value> = reference["findings"].as_array().cloned().unwrap_or_default();
    let again = format!("globberator check {recipe}");
    for f in entry["sculpt"]["faults"].as_array().into_iter().flatten() {
        out.push(json!({"code": f["code"], "severity": "error", "owner": {"sculptOps": [{"id": f["op"], "path": f["path"]}]}, "detail": f, "lod": "rest", "frame": {"pose": "rest", "time": null}, "reproduce": format!("globberator sculpt preview {recipe} --out DIR")}));
    }
    for g in entry["seams"]["gates"].as_array().into_iter().flatten().filter(|g| g["pass"] == false) {
        out.push(json!({"code": format!("gate.{}", g["gate"].as_str().unwrap_or("")), "severity": "error", "detail": g["failed"], "reproduce": again}));
    }
    for c in entry["anatomy"]["checks"].as_array().into_iter().flatten().filter(|c| c["pass"] == false) {
        out.push(json!({"code": "anatomy.check", "severity": if c["required"] == true { "error" } else { "warning" }, "detail": c, "lod": "rest", "reproduce": format!("globberator anatomy validate {recipe}")}));
    }
    out
}

/// Which checks passed, failed, were skipped or need an artist's eye.
fn review_summary(entry: &Value, reference: &Value, rig_only: bool) -> Value {
    let (mut passed, mut failed, mut skipped, mut artistic) = (vec![], vec![], vec![], vec![]);
    let mut put = |name: String, v: &Value| match v.as_bool() { Some(true) => passed.push(name), Some(false) => failed.push(name), None => skipped.push(json!({"check": name, "reason": "not run"})) };
    put("anatomy".into(), &entry["anatomy"]["pass"]);
    if entry["sculpt"].is_null() { skipped.push(json!({"check": "sculpt", "reason": "no sculpt stack"})); } else { put("sculpt".into(), &entry["sculpt"]["pass"]); put("seams".into(), &entry["seams"]["pass"]); }
    if reference.is_null() {
        skipped.push(json!({"check": "reference", "reason": "no locked reference manifest (run init --references)"}));
    } else {
        for c in reference["checks"]["passed"].as_array().into_iter().flatten() { passed.push(format!("reference {}: {}", c["source"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or(""))); }
        for c in reference["checks"]["failed"].as_array().into_iter().flatten() { failed.push(format!("reference {}: {}", c["source"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or(""))); }
        for c in reference["checks"]["unevaluated"].as_array().into_iter().flatten() { skipped.push(json!({"check": format!("reference {}: {}", c["source"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or("")), "reason": c["reason"]})); }
        for s in reference["checks"]["unevaluatedSources"].as_array().into_iter().flatten() { skipped.push(json!({"check": format!("reference view {}", s["source"].as_str().unwrap_or("")), "reason": s["reason"]})); }
        for f in reference["findings"].as_array().into_iter().flatten().filter(|f| f["severity"] == "advisory") { artistic.push(json!({"look": f["detail"], "source": f["source"], "evidence": f["evidence"]})); }
    }
    if rig_only { skipped.push(json!({"check": "clips", "reason": "rig only"})); }
    artistic.push(json!({"look": "the reference-matched view and its complement against the brief: silhouette, proportions, the features that make the creature recognisable"}));
    artistic.push(json!({"look": "joins and continuity from the complementary view; deformation in the clip strips"}));
    json!({"passed": passed, "failed": failed, "skipped": skipped, "artistic": artistic})
}

/// Reference image beside the matching render (PNG references only).
fn side_by_side(reference: &Path, render: &Image) -> Result<Image> {
    let bytes = std::fs::read(reference)?;
    let (w, h, rgba) = Image::load_png(&bytes).context("reference must be a PNG for side-by-side comparison")?;
    // Scale the reference to the render height (nearest).
    let th = render.h;
    let tw = (w as f64 * th as f64 / h as f64).round() as usize;
    let mut img = Image::new(tw, th, [255; 3]);
    for y in 0..th { for x in 0..tw {
        let (sx, sy) = ((x * w / tw).min(w - 1), (y * h / th).min(h - 1));
        let p = &rgba[4 * (sy * w + sx)..];
        img.set(x, y, [p[0], p[1], p[2]]);
    } }
    let mut out = Image::new(tw + render.w, th, [255; 3]);
    out.blit(&img, 0, 0);
    out.blit(render, tw, 0);
    out.text(8, 8, "REFERENCE", 2, [200, 30, 30]);
    out.text(tw + 8, 8, "CANDIDATE", 2, [200, 30, 30]);
    Ok(out)
}

pub struct CandidateArgs<'a> { pub note: &'a str, pub views: Vec<String>, pub clips: Vec<String>, pub ref_view: Option<String> }

pub fn candidate(dir: &Path, recipe_path: &Path, a: &CandidateArgs) -> Result<Value> {
    candidate_with_motion(dir, recipe_path, true, a)
}

pub fn candidate_with_motion(dir: &Path, recipe_path: &Path, with_motion: bool, a: &CandidateArgs) -> Result<Value> {
    if !with_motion && !a.clips.is_empty() { bail!("--rig-only cannot be combined with --clips"); }
    let mut state = load(dir)?;
    let n = state["candidates"].as_array().unwrap().len();
    let id = format!("{n:03}");
    let cdir = dir.join("candidates").join(&id);
    std::fs::create_dir_all(&cdir)?;
    let recipe = Recipe::load(recipe_path)?;
    require_reference(&state, &recipe)?;
    std::fs::write(cdir.join("recipe.json"), crate::jsfmt::pretty(&recipe.0) + "\n")?;
    let src = Source::from_recipe(&recipe, None, with_motion)?;
    let (anatomy, sculpt) = match &src {
        Source::Asset { asset, .. } => (crate::anatomy::validate(&recipe, asset)?, crate::sculpt::repair(&recipe, asset, None, None)?.unwrap_or(Value::Null)),
        _ => unreachable!("candidate source comes from a recipe"),
    };
    // A sculpted candidate also carries its seam gates (membranes, sculpt,
    // connections) from a game build, so accept can refuse a stack that
    // breaks a seam even where the stack itself passes.
    let seams = if sculpt.is_null() { Value::Null } else {
        let opts = crate::pipeline::BuildOptions { anim: with_motion, texture: 64, ao_rays: 1, checks: crate::checks::Plan::none(), ..Default::default() };
        let res = crate::pipeline::build_asset(&recipe, &opts)?;
        let gates = crate::cmd::seam_gates(&res.report);
        json!({"pass": gates.iter().all(|g| g["pass"] == true), "gates": gates})
    };
    let rdir = cdir.join("renders");
    let ra = RenderArgs { views: a.views.clone(), width: 900, height: 600, ..Default::default() };
    let views = render_views(&src, &rdir, &ra, "")?;
    let mut strips = vec![];
    for c in &a.clips {
        let r = render_views(&src, &rdir, &RenderArgs { views: vec!["side".into()], clip: Some(c.clone()), frames: 8, width: 600, height: 400, ..Default::default() }, "")?;
        strips.push(r["files"].as_array().unwrap().last().cloned().unwrap_or(Value::Null));
    }
    let mut compare = Value::Null;
    if let (Some(rv), Some(r0)) = (&a.ref_view, state["references"].as_array().and_then(|r| r.first()).and_then(Value::as_str)) {
        let img = render_one(&src, rv, None, 0.0, &RenderArgs { width: 900, height: 600, ..Default::default() })?;
        match side_by_side(Path::new(r0), &img) {
            Ok(sb) => { let f = rdir.join(format!("compare_{rv}.png")); sb.save(&f)?; compare = json!(f.display().to_string()); }
            Err(e) => compare = json!(format!("no comparison: {e}")),
        }
    }
    let comparison = crate::project::compare(&state, &src, &rdir, &a.clips)?;
    // The locked references: compared with the last accepted candidate, so a
    // held-out view that regresses is found.
    let reference = match &src {
        Source::Asset { asset, .. } => reference_evidence(&state, &recipe, asset, &cdir)?,
        _ => Value::Null,
    };
    let mut plots = vec![];
    if let Source::Asset { asset, clips } = &src {
        for c in clips.iter().filter(|c| a.clips.contains(&c.name)) {
            if let Some(p) = contact_plot(asset, c, &rdir.join(format!("contacts_{}.png", c.name)))? { plots.push(p); }
        }
    }
    let describe = crate::ops::describe_recipe(&recipe)?;
    let clip_report: Vec<Value> = match &src { Source::Asset { clips, .. } => clips.iter().map(|c| c.report.clone()).collect(), _ => vec![] };
    let (proportions, vs_reference, rest_pose, rom, rom_strips) = match src {
        Source::Asset { asset: owned, .. } => {
            let asset = &owned;
            let p = crate::diag::proportions(asset);
            let c = crate::diag::compare_proportions(&p, &state["referenceRatios"]);
            // The rest-pose and range-of-motion checks need no clips: run both
            // at every candidate, and strip every joint the sweep flags.
            let apps = crate::diag::appendages(&recipe, asset);
            let fusion = crate::diag::rest_fusion(asset, &apps);
            let (js, clip, report) = crate::rom::sweep(asset, &recipe, &apps);
            let flags = crate::gates::rom_flags(&report);
            let mut names: Vec<String> = flags.iter().filter_map(|f| f["bone"].as_str().map(String::from)).collect();
            names.sort();
            names.dedup();
            let rest = json!(crate::gates::rest_flags(&fusion));
            let strips = crate::rom::strips(owned, &js, clip, &report, &names, &rdir.join("rom"))?;
            (p, c, rest, json!(flags), json!(strips))
        }
        _ => (Value::Null, Value::Null, Value::Null, Value::Null, Value::Null),
    };
    let report = json!({"anatomy":anatomy,"describe": describe, "clips": clip_report, "proportions": proportions, "proportionsVsReference": vs_reference, "restPose": rest_pose, "rom": rom, "romStrips": rom_strips});
    std::fs::write(cdir.join("report.json"), crate::jsfmt::pretty(&report) + "\n")?;
    let entry = json!({"anatomy":anatomy,"sculpt":sculpt,"seams":seams,"rigOnly":!with_motion,"standardComparison": comparison, "id": id, "note": a.note, "status": "pending", "recipe": cdir.join("recipe.json").display().to_string(),
        "contactSheet": views["contactSheet"], "compare": compare, "strips": strips, "renders": views["files"],
        "proportionsVsReference": vs_reference, "restPose": rest_pose, "rom": rom, "romStrips": rom_strips, "report": cdir.join("report.json").display().to_string(),
        "contactPlots": plots});
    let mut entry = entry;
    if !reference.is_null() { entry["reference"] = reference_entry(&reference, &state["accepted"]); }
    let findings = collect_findings(&entry, &reference, &cdir.join("recipe.json").display().to_string());
    std::fs::write(cdir.join("findings.json"), crate::jsfmt::pretty(&json!(findings)) + "\n")?;
    entry["findings"] = json!({"file": cdir.join("findings.json"), "count": findings.len(),
        "errors": findings.iter().filter(|f| f["severity"] == "error").count()});
    entry["review"] = review_summary(&entry, &reference, !with_motion);
    state["candidates"].as_array_mut().unwrap().push(entry.clone());
    save(dir, &state)?;
    Ok(json!({"candidate": entry, "look": "Compare the reference-matched view with the reference, then check the complementary view, the head and paw close-ups, the strips of any clip you changed and the range-of-motion strips (romStrips). Look for anatomy, not checkboxes: feet standing on their pads, joints folding the way the animal's do, ears, horns and fins standing clear of the head and body, a smooth neck-to-chest taper, a tail that continues the spine. Name each finding by view, frame or joint pose (side: muzzle too short; walk 0.30 s, rear: web between hind legs), fix the skin before judging motion, then accept or reject."}))
}

fn pick<'a>(state: &'a mut Value, id: Option<&str>) -> Result<&'a mut Value> {
    let c = state["candidates"].as_array_mut().unwrap();
    match id {
        Some(i) => c.iter_mut().find(|x| x["id"] == i).ok_or_else(|| anyhow!("no candidate {i}")),
        None => c.iter_mut().rev().find(|x| x["status"] == "pending").ok_or_else(|| anyhow!("no pending candidate")),
    }
}

/// The candidate against the run's locked references and, when one is
/// accepted, against the accepted candidate's comparison. Null without a lock.
fn reference_evidence(state: &Value, recipe: &Recipe, asset: &gb_rig::Asset, cdir: &Path) -> Result<Value> {
    let Some(lp) = state["referenceLock"].as_str() else { return Ok(Value::Null) };
    let lock: Value = serde_json::from_str(&std::fs::read_to_string(lp)?)?;
    let (m, _, _) = crate::reference::load_manifest(Path::new(lock["manifest"].as_str().unwrap_or("")))?;
    let current = crate::reference::lock_id(&lock);
    let compare = |recipe: &Recipe, asset: &gb_rig::Asset, cdir: &Path, out: &str, prev: Option<&Value>| crate::reference::compare(&lock,
        &crate::reference::Subject::from_asset(asset, &cdir.join("recipe.json").display().to_string()), &crate::reference::CompareArgs {
        out: Some(&cdir.join(out)), against: prev,
        owners: Some(crate::reference::Owners { recipe, asset: Some(asset), limits: m.design.limits.clone() }), measured: None,
        reproduce: format!("globberator reference compare {} --lock {lp} --out DIR", cdir.join("recipe.json").display()) });
    // The accepted candidate's comparison with this lock; one accepted before
    // the lock existed is compared now, beside its own report.
    let accepted = state["accepted"].as_str().and_then(|acc| state["candidates"].as_array().unwrap().iter().find(|x| x["id"] == acc));
    let prev = match accepted {
        None => None,
        Some(x) => {
            let stored = x["reference"]["report"].as_str().map(|p| -> Result<Value> { Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?) }).transpose()?;
            match stored {
                Some(v) if v["lockId"] == current.as_str() => Some(v),
                _ => {
                    let r = Recipe::load(Path::new(x["recipe"].as_str().context("accepted candidate recipe")?))?;
                    let a = gb_rig::assemble(&r, &Default::default())?;
                    let adir = Path::new(x["recipe"].as_str().unwrap()).parent().map(Path::to_path_buf).unwrap_or_default();
                    Some(compare(&r, &a, &adir, "reference_baseline", None)?)
                }
            }
        }
    };
    compare(recipe, asset, cdir, "reference", prev.as_ref())
}

/// What a candidate keeps of its comparison: enough to refuse promotion,
/// with the lock and the accepted baseline it was measured against.
fn reference_entry(reference: &Value, baseline: &Value) -> Value {
    let held = reference["findings"].as_array().into_iter().flatten().any(|f| f["code"] == "reference.heldOutRegression");
    json!({"pass": reference["checks"]["pass"], "report": reference["report"], "sheet": reference["sheet"], "checks": reference["checks"],
        "lockId": reference["lockId"], "baseline": baseline, "heldOutRegression": held, "against": reference["against"]["subject"],
        "views": reference["sources"].as_array().into_iter().flatten().map(|s| json!({"id": s["id"], "status": s["status"], "holdout": s["holdout"], "iou": s["metrics"]["iou"],
            "contourP95": s["metrics"]["contour"]["p95"], "landmarkError": s["metrics"]["landmarks"]["meanError"], "overlay": s["overlay"], "rigOverlay": s["rigOverlay"], "reason": s["reason"]})).collect::<Vec<_>>()})
}

fn require_reference(state: &Value, recipe: &Recipe) -> Result<()> {
    if !state["anatomy"].is_null() && crate::jsfmt::normalize(recipe.get("anatomy").clone()) != state["anatomy"] {
        bail!("run anatomy changed or missing. Start a new run to change the reference");
    }
    Ok(())
}

pub fn accept(dir: &Path, id: Option<&str>, note: Option<&str>) -> Result<Value> { accept_with(dir, id, note, false) }

/// `allow_regression`: accept a candidate whose held-out view regressed,
/// recording that the trade was deliberate.
pub fn accept_with(dir: &Path, id: Option<&str>, note: Option<&str>, allow_regression: bool) -> Result<Value> {
    let mut state = load(dir)?;
    // Promotion needs evidence for the current lock and the current accepted
    // baseline: a candidate made before the lock, or queued behind one that
    // was accepted since, is compared again first.
    let mut recomputed = None;
    if let Some(lp) = state["referenceLock"].as_str() {
        let current = crate::reference::lock_id(&serde_json::from_str(&std::fs::read_to_string(lp)?)?);
        let c = pick(&mut state, id)?.clone();
        if c["reference"]["lockId"] != current.as_str() || c["reference"]["baseline"] != state["accepted"] {
            let recipe = Recipe::load(Path::new(c["recipe"].as_str().context("candidate recipe")?))?;
            let asset = gb_rig::assemble(&recipe, &Default::default())?;
            let cdir = dir.join("candidates").join(c["id"].as_str().unwrap_or(""));
            let reference = reference_evidence(&state, &recipe, &asset, &cdir)?;
            let mut e = reference_entry(&reference, &state["accepted"]);
            e["recomputed"] = json!(format!("at accept: the stored comparison was for {}", if c["reference"].is_null() { "no lock".to_string() }
                else if c["reference"]["lockId"] != current.as_str() { "another lock".to_string() }
                else { format!("baseline {}", c["reference"]["baseline"].as_str().unwrap_or("none")) }));
            recomputed = Some(e);
        }
    }
    if let Some(e) = recomputed {
        // Kept with the candidate whatever the verdict, so a refusal can be inspected.
        pick(&mut state, id)?["reference"] = e;
        save(dir, &state)?;
    }
    let c = pick(&mut state, id)?;
    if c["reference"]["pass"] == false {
        let names: Vec<String> = c["reference"]["checks"]["failed"].as_array().into_iter().flatten().chain(c["reference"]["checks"]["unevaluated"].as_array().into_iter().flatten())
            .filter(|x| x["required"] == true).map(|x| format!("{}: {}", x["source"].as_str().unwrap_or(""), x["name"].as_str().unwrap_or(""))).collect();
        bail!("required reference checks fail or are unevaluated ({}); see {}", names.join(", "), c["reference"]["report"].as_str().unwrap_or("the comparison"));
    }
    if c["reference"]["heldOutRegression"] == true {
        if !allow_regression {
            bail!("a held-out reference view regressed against the last accepted candidate; reject this one, or accept with --allow-regression and a note saying why");
        }
        if note.is_none_or(|n| n.trim().is_empty()) {
            bail!("--allow-regression needs a --note saying why the held-out view may regress");
        }
        c["reference"]["regressionAccepted"] = json!(true);
    }
    if c["anatomy"]["pass"] == false { 
        let failed: Vec<String> = c["anatomy"]["checks"].as_array().into_iter().flatten().filter(|x| x["required"] == true && x["pass"] == false)
            .map(|x| format!("{} is {} and should be {} ± {}", x["name"].as_str().unwrap_or(""), x["actual"], x["target"], x["tolerance"])).collect();
        bail!("correct required anatomy checks before accepting: {}", failed.join("; "));
    }
    // The last accepted candidate stays current until a replacement's
    // sculpt stack passes its repair checks.
    if c["sculpt"]["pass"] == false {
        bail!("the sculpt stack fails its repair checks ({}); apply the suggested smaller edit and submit a new candidate, or reject this one to return to the last accepted",
            c["sculpt"]["faults"].as_array().into_iter().flatten().map(|f| format!("{} at {}", f["code"].as_str().unwrap_or(""), f["path"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", "));
    }
    if c["seams"]["pass"] == false {
        let failed: Vec<String> = c["seams"]["gates"].as_array().into_iter().flatten().filter(|g| g["pass"] != true).map(|g| {
            let names: Vec<&str> = g["detail"].as_array().into_iter().flatten().filter(|d| d["pass"] == false).filter_map(|d| d["name"].as_str()).collect();
            format!("{}{}", g["gate"].as_str().unwrap_or(""), if names.is_empty() { String::new() } else { format!(" ({})", names.join(", ")) })
        }).collect();
        bail!("the sculpted candidate fails its seam gates: {}; fix them and submit a new candidate, or reject this one to return to the last accepted", failed.join(", "));
    }
    c["status"] = json!("accepted");
    if let Some(n) = note { c["review"] = json!(n); }
    let (cid, recipe) = (c["id"].clone(), c["recipe"].clone());
    state["accepted"] = cid.clone();
    save(dir, &state)?;
    Ok(json!({"accepted": cid, "recipe": recipe}))
}

pub fn reject(dir: &Path, id: Option<&str>, note: Option<&str>) -> Result<Value> {
    let mut state = load(dir)?;
    let c = pick(&mut state, id)?;
    c["status"] = json!("rejected");
    if let Some(n) = note { c["review"] = json!(n); }
    let cid = c["id"].clone();
    let back = match state["accepted"].as_str() {
        Some(a) => state["candidates"].as_array().unwrap().iter().find(|x| x["id"] == a).map(|x| x["recipe"].clone()).unwrap_or(Value::Null),
        None => state["start"].clone(),
    };
    save(dir, &state)?;
    Ok(json!({"rejected": cid, "rollback": back, "next": "edit the rollback recipe and submit a new candidate"}))
}

pub fn status(dir: &Path) -> Result<Value> { load(dir) }

/// Build the accepted candidate, run the gates,
/// render the review MP4 and the final contact sheet.
pub fn finish(dir: &Path, opts: &crate::BuildOptions, video_seconds: f64) -> Result<Value> {
    let state = load(dir)?;
    let acc = state["accepted"].as_str().ok_or_else(|| anyhow!("no accepted candidate"))?;
    let rp = state["candidates"].as_array().unwrap().iter().find(|x| x["id"] == acc).and_then(|x| x["recipe"].as_str()).unwrap().to_string();
    let recipe = Recipe::load(Path::new(&rp))?;
    require_reference(&state, &recipe)?;
    let fdir = dir.join("final");
    std::fs::create_dir_all(&fdir)?;
    // Invalidate any stale approval before rewriting a previous export.
    let manifest = fdir.join("summary.json");
    if manifest.try_exists()? { std::fs::remove_file(&manifest)?; }
    let opts = &crate::BuildOptions { checks: crate::checks::Plan::of(None, false)?, ..opts.clone() };
    let out = crate::cmd::write_build(&recipe, opts, &fdir, None, true, false)?;
    if out["anatomy"]["pass"] == false { bail!("required anatomy checks failed on final build"); }
    let glb_path = PathBuf::from(out["glb"].as_str().unwrap());
    let src = Source::from_glb(&glb_path, 0)?;
    let clips = src.clip_names();
    let mp4 = fdir.join("review.mp4");
    let video = if clips.is_empty() { Value::Null } else { render_video(&src, &mp4, &clips, "three_quarter", video_seconds, 30.0, 960, 540, true)? };
    let views = ["side", "front", "three_quarter", "top", "head", "paw"];
    let mut tiles = vec![];
    for v in views { tiles.push((v.to_string(), render_one(&src, v, None, 0.0, &RenderArgs { width: 800, height: 533, ..Default::default() })?)); }
    let lod_count = match &src { Source::Glb { glb, .. } => glb.mesh_nodes().len(), _ => 1 };
    let mut lod_tiles = vec![];
    for l in 0..lod_count {
        let s = Source::from_glb(&glb_path, l)?;
        lod_tiles.push((format!("LOD{l}"), render_one(&s, "three_quarter", None, 0.0, &RenderArgs { width: 800, height: 533, ..Default::default() })?));
    }
    tiles.extend(lod_tiles);
    let sheet = contact_sheet(&tiles, 3, Some(&format!("{} - final review", recipe.name())));
    let sheet_path = fdir.join("contact_sheet.png");
    sheet.save(&sheet_path)?;
    let comparison = crate::project::compare(&state, &src, &fdir, &clips)?;
    std::fs::copy(&rp, fdir.join("recipe.json"))?;
    // The delivered GLB against the locked references: a clean export with
    // the wrong silhouette still fails its declared design checks.
    let reference = match state["referenceLock"].as_str() {
        Some(lp) => {
            let lock: Value = serde_json::from_str(&std::fs::read_to_string(lp)?)?;
            // Design proportions as the delivered build measured them, before export scaling.
            let built: Value = serde_json::from_str(&std::fs::read_to_string(out["report"].as_str().context("final build report")?)?)?;
            let c = crate::reference::compare(&lock, &crate::reference::Subject::from_glb(&glb_path, 0)?, &crate::reference::CompareArgs {
                out: Some(&fdir.join("reference")), against: None, owners: None, measured: built.get("restProportions").map(|p| (p, "the delivered build, before export scaling")), reproduce: format!("globberator reference compare --glb {} --lock {lp} --out DIR", glb_path.display()) })?;
            crate::reference::gate(&c)
        }
        None => Value::Null,
    };
    let summary = json!({
        "pass": out["gates"]["pass"] == true && out["gates"]["complete"] == true && reference["pass"] != false, "referenceGate": reference,
        "standardComparison": comparison,
        "recipe": rp, "build": out, "video": video, "contactSheet": sheet_path.display().to_string(),
        "brief": state["brief"], "references": state["references"],
        "humanGate": "All gates must pass. Show the user review.mp4, contact_sheet.png and the GLB with the brief and references, stating every unresolved finding and warning flag plainly; they approve or send it back.",
    });
    std::fs::write(fdir.join("summary.json"), crate::jsfmt::pretty(&summary) + "\n")?;
    let _ = j::s(&summary, "recipe");
    Ok(summary)
}
