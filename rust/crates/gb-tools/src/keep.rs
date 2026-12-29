//! `keep`: fix one version of a recipe under an ID, then export and check that
//! copy while editing goes on. Results belong to the ID, never to the live file.
//!
//! Each writer has its own file, so none can overwrite another's:
//! `version.json` and `recipe.json` are written once, `check.json` by the
//! checking process and `decision.json` by the user's override or rejection.
//! `deliver` copies the files that were checked, and never builds them again.
use crate::cmd::{build_options, write_build, Args};
use crate::delta;
use crate::render::{render_one, render_video, RenderArgs, Source};
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::{json as j, Recipe};
use gb_render::contact_sheet;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::TryLockError;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long a check may take to start before it counts as interrupted.
const START: Duration = Duration::from_secs(15);
/// Build settings a kept version may fix. Anything else is refused.
const OPTIONS: [&str; 11] = ["no-anim", "dense", "root-motion", "voxel", "smoothing", "clips", "lods", "texture", "texture-padding", "ao-rays", "sculpt"];

/// The reference views a version is held to, copied into its folder.
const LOCK: &str = "reference.lock.json";
/// What a delivery holds.
pub const DELIVERY: &str = "delivery.json";
pub const DELIVERY_FORMAT: &str = "globberator.delivery";

/// The engine's own code, not its version number, which stays the same between
/// source builds.
const ENGINE: &str = env!("GB_ENGINE_DIGEST");

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
fn artifact_limit(kind: &str) -> u64 {
    if kind == "glb" { gb_core::asset_io::GLB_BYTES } else { gb_core::asset_io::DATA_BYTES }
}
fn sha(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }
fn read(p: &Path) -> Result<Value> { serde_json::from_slice(&gb_core::file_access::read_data(p).with_context(|| p.display().to_string())?).with_context(|| format!("{} is not valid JSON", p.display())) }
/// Written whole or not at all, so a reader never sees half a file.
fn write(p: &Path, v: &Value) -> Result<()> { replace(p, (crate::jsfmt::pretty(v) + "\n").as_bytes()) }
fn replace(p: &Path, bytes: &[u8]) -> Result<()> {
    gb_core::file_access::write_data(p, bytes).with_context(|| p.display().to_string())
}

/// Where a recipe's kept versions live: in a folder of its own beside it,
/// unless told otherwise.
pub fn folder(recipe: &Path, out: Option<&str>) -> PathBuf {
    let name = recipe.file_name().and_then(|n| n.to_str()).unwrap_or("recipe");
    match out { Some(o) => PathBuf::from(o), None => recipe.parent().unwrap_or(Path::new("")).join("kept").join(name.strip_suffix(".json").unwrap_or(name)) }
}

/// Which recipe a version is of: its path as seen from the versions folder, so
/// it still holds when a project is moved. The folder must exist.
fn source(recipe: &Path, root: &Path) -> Result<String> {
    let whole = |p: &Path| gb_core::file_access::canonicalize(if p.as_os_str().is_empty() { Path::new(".") } else { p }).with_context(|| p.display().to_string());
    // The recipe itself may be gone when its versions are asked for.
    let to = whole(recipe.parent().unwrap_or(Path::new("")))?.join(recipe.file_name().context("the recipe has no file name")?);
    let from = whole(root)?;
    let shared = from.components().zip(to.components()).take_while(|(a, b)| a == b).count();
    if shared == 0 { return Ok(to.display().to_string()); }
    let mut parts = vec!["..".to_string(); from.components().count() - shared];
    parts.extend(to.components().skip(shared).map(|c| c.as_os_str().to_string_lossy().into_owned()));
    Ok(parts.join("/"))
}

/// The versions of one recipe. A folder given with `--out` may hold others.
fn versions(root: &Path, source: &str) -> Result<Vec<PathBuf>> {
    let mut of = vec![];
    for v in all_versions(root)? { if read(&v.join("version.json"))?["source"] == source { of.push(v); } }
    Ok(of)
}

fn all_versions(root: &Path) -> Result<Vec<PathBuf>> {
    if !gb_core::file_access::exists(root) { return Ok(vec![]); }
    let mut all: Vec<PathBuf> = gb_core::file_access::read_dir(root).with_context(|| root.display().to_string())?.filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| gb_core::file_access::is_file(p.join("version.json"))).collect();
    all.sort();
    Ok(all)
}

/// The recipe bytes a version fixed, refused if anything changed them since.
fn bytes(dir: &Path, version: &Value) -> Result<Vec<u8>> {
    let b = gb_core::file_access::read_data(dir.join("recipe.json"))?;
    ensure!(version["recipeSha256"] == sha(&b).as_str(), "{} was edited after it was kept; keep the edit as a new version instead", dir.join("recipe.json").display());
    Ok(b)
}

/// The views a version fixed, refused if anything changed them since.
fn locked(dir: &Path, version: &Value) -> Result<Option<Value>> {
    if version["references"].is_null() { return Ok(None); }
    let file = dir.join(LOCK);
    let b = gb_core::file_access::read_data(&file).with_context(|| file.display().to_string())?;
    ensure!(version["referencesSha256"] == sha(&b).as_str(), "{} was changed after the version was kept; give the views again with --references FILE, or --references none", file.display());
    Ok(Some(serde_json::from_slice(&b)?))
}

fn running(dir: &Path) -> bool { matches!(gb_core::file_access::open(dir.join("check.lock")).map(|f| f.try_lock_shared()), Ok(Err(TryLockError::WouldBlock))) }

/// Whether the check was asked for so recently that it may not have the lock yet.
fn starting(dir: &Path) -> bool {
    ["check.log", "version.json"].iter().filter_map(|f| gb_core::file_access::metadata(dir.join(f)).ok()?.modified().ok())
        .any(|t| t.elapsed().is_ok_and(|e| e < START))
}

/// What no longer matches the check of this version, if anything: its recipe
/// copy or a file the check wrote.
fn damage(dir: &Path, version: &Value, check: &Value) -> Option<String> {
    if let Err(e) = bytes(dir, version) { return Some(format!("{e:#}")); }
    for (k, file) in check["files"].as_object().into_iter().flatten() {
        let file = dir.join(file.as_str().unwrap_or(""));
        match gb_core::asset_io::read(&file, artifact_limit(k)) {
            Err(_) => return Some(format!("{} is missing", file.display())),
            Ok(b) if check["sha256"][k] != sha(&b).as_str() => return Some(format!("{} was changed after it was checked", file.display())),
            Ok(_) => {}
        }
    }
    None
}

/// One version as it stands: pending, passed, failed, error, interrupted,
/// stale (checked by another build of the engine) or damaged (its files are no
/// longer the ones that were checked), and whether it is finished.
pub fn state(dir: &Path) -> Result<Value> {
    let version = read(&dir.join("version.json"))?;
    let check = dir.join("check.json");
    let mut s = json!({"id": version["id"], "note": version["note"], "folder": dir.display().to_string()});
    if !version["references"].is_null() { s["references"] = json!(dir.join(LOCK).display().to_string()); }
    if !version["standardUnavailable"].is_null() { s["standard"] = json!({"unavailable": version["standardUnavailable"]}); }
    // Asked first: a check writes its result before it lets go of the lock.
    let running = running(dir);
    let status = if gb_core::file_access::is_file(&check) {
        let c = read(&check)?;
        for k in ["against", "changes", "failures", "reference", "standard", "error", "seconds"] { if !c[k].is_null() { s[k] = c[k].clone(); } }
        // Joined here, so they hold from whatever folder this is asked in.
        for w in s.pointer_mut("/reference/worse").and_then(Value::as_array_mut).into_iter().flatten() { w["overlay"] = json!(dir.join(w["overlay"].as_str().unwrap_or("")).display().to_string()); }
        for (k, file) in c["files"].as_object().into_iter().flatten() { s["files"][k] = json!(dir.join(file.as_str().unwrap_or("")).display().to_string()); }
        let was = c["status"].as_str().unwrap_or("error").to_string();
        if was == "error" { was }
        else if let Some(problem) = damage(dir, &version, &c) { s["was"] = json!(was); s["problem"] = json!(problem); "damaged".into() }
        else if c["engine"] != ENGINE { s["was"] = json!(was); s["problem"] = json!("another build of the engine checked it; keep the recipe again to check it with this one"); "stale".into() }
        else { was }
    } else if running || starting(dir) { "pending".into() } else { "interrupted".into() };
    let decision = dir.join("decision.json");
    let decided = if gb_core::file_access::is_file(&decision) { read(&decision)? } else { Value::Null };
    if !decided.is_null() { s["decision"] = decided.clone(); }
    s["check"] = json!(status);
    s["finished"] = json!(decided["is"] != "rejected" && (status == "passed" || status == "failed" && decided["is"] == "overridden"));
    Ok(s)
}

/// The newest good version of the same recipe before `dir`, which its findings
/// are read against, and whether another build of the engine checked it.
fn baseline(dir: &Path) -> Result<Option<(PathBuf, bool)>> {
    let root = dir.parent().unwrap_or(Path::new(""));
    let source = read(&dir.join("version.json"))?["source"].as_str().unwrap_or("").to_string();
    for v in versions(root, &source)?.into_iter().rev().filter(|v| v.file_name() < dir.file_name()) {
        let s = state(&v)?;
        let (stale, decided) = (s["check"] == "stale", &s["decision"]["is"]);
        let good = stale && decided != "rejected" && (s["was"] == "passed" || decided == "overridden");
        if s["finished"] == true || good { return Ok(Some((v, stale))); }
    }
    Ok(None)
}

/// The locked views this version is held to: those it is given, or else those of
/// the version before it. `none` lets go of them.
fn references(recipe: &Recipe, path: &Path, before: Option<&PathBuf>, asked: Option<&str>) -> Result<Option<Value>> {
    let Some(file) = asked else { return before.map_or(Ok(None), |v| locked(v, &read(&v.join("version.json"))?)) };
    if file == "none" { return Ok(None); }
    let given = read(Path::new(file))?;
    if given["format"] == crate::reference::LOCK_FORMAT { return Ok(Some(given)); }
    // A manifest is fitted once, to this recipe, and later versions keep the fit.
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    crate::reference::lock(Path::new(file), &crate::reference::Subject::from_asset(&asset, &path.display().to_string())).map(Some)
}

/// Fix the recipe's current bytes and build settings under a new ID. The same
/// bytes, settings and references on the same engine give back the version they have,
/// unless the references differ from the last version's: the next version takes over
/// what the last one was held to, so a change of them has to be the last.
pub fn fix(recipe: &Path, a: &Args) -> Result<(PathBuf, bool)> {
    let text = gb_core::file_access::read_data(recipe).with_context(|| recipe.display().to_string())?;
    let value: Value = serde_json::from_slice(&text).with_context(|| format!("{} is not valid JSON", recipe.display()))?;
    let made = Recipe::from_value(value)?;
    let mut options = vec![];
    for k in OPTIONS {
        if a.flag(k) { options.push(format!("--{k}")); }
        if let Some(v) = a.get(k) { options.extend([format!("--{k}"), v.to_string()]); }
    }
    build_options(&Args::parse(&options))?;
    let hash = sha(&text);
    let root = folder(recipe, a.get("out"));
    gb_core::file_access::create_dir_all(&root).with_context(|| root.display().to_string())?;
    let source = source(recipe, &root)?;
    let earlier = versions(&root, &source)?;
    let lock = references(&made, recipe, earlier.last(), a.get("references"))?;
    let lock_id = lock.as_ref().map(crate::reference::lock_id);
    // The project's own standard is only for looking at, so losing it stops nothing.
    let chosen = crate::project::folder(a.get("project")).and_then(|p| crate::project::selected(&p, a.get("standard")))
        .and_then(|dir| dir.map(|d| Ok(json!({"folder": d, "sha256": sha(&gb_core::file_access::read(d.join("asset.glb"))?)}))).transpose());
    let (standard, unavailable) = match chosen {
        Ok(s) => (s, None),
        Err(e) if a.get("standard").is_none() => (None, Some(format!("{e:#}"))),
        Err(e) => return Err(e),
    };
    let settled = match earlier.last() { Some(v) => read(&v.join("version.json"))?["references"] == json!(lock_id), None => true };
    for v in earlier.into_iter().rev().filter(|_| settled) {
        let old = read(&v.join("version.json"))?;
        // A copy that someone edited is not this version any more.
        let same = old["recipeSha256"] == hash.as_str() && old["options"] == json!(options) && old["engine"] == ENGINE && bytes(&v, &old).is_ok() && locked(&v, &old).is_ok()
            && old["references"] == json!(lock_id) && old["standard"] == json!(standard)
            && old["standardUnavailable"] == json!(unavailable);
        if same && state(&v)?["check"] != "stale" { return Ok((v, false)); }
    }
    let mut n = gb_core::file_access::read_dir(&root)?.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<usize>().ok()).max().unwrap_or(0) + 1;
    // Creating the folder claims the number, so two versions never share one.
    let dir = loop {
        let dir = root.join(format!("{n:04}"));
        match gb_core::file_access::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e).with_context(|| dir.display().to_string()),
        }
    };
    replace(&dir.join("recipe.json"), &text)?;
    let lock_bytes = lock.map(|l| crate::jsfmt::pretty(&l) + "\n");
    if let Some(l) = &lock_bytes { replace(&dir.join(LOCK), l.as_bytes())?; }
    write(&dir.join("version.json"), &json!({"id": format!("{n:04}-{}", &hash[..8]), "recipeSha256": hash, "options": options, "engine": ENGINE,
        "engineVersion": env!("CARGO_PKG_VERSION"), "source": source, "references": lock_id, "referencesSha256": lock_bytes.map(|l| sha(l.as_bytes())), "standard": standard, "standardUnavailable": unavailable, "note": a.get("note"), "created": now()}))?;
    Ok((dir, true))
}

/// Export and check one fixed version, and write its result.
pub fn check(dir: &Path) -> Result<()> {
    let lock = gb_core::file_access::create(dir.join("check.lock"))?;
    let mut tries = 0;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            // Someone reading the status holds it for an instant. Longer than
            // that, another process is checking this version.
            Err(TryLockError::WouldBlock) if tries < 20 => { tries += 1; std::thread::sleep(Duration::from_millis(50)); }
            Err(TryLockError::WouldBlock) => return Ok(()),
            Err(TryLockError::Error(e)) => return Err(e.into()),
        }
    }
    let done = dir.join("check.json");
    if gb_core::file_access::is_file(&done) && !matches!(state(dir)?["check"].as_str(), Some("error" | "damaged")) { return Ok(()); }
    let t = Instant::now();
    let mut result = checked(dir).unwrap_or_else(|e| json!({"status": "error", "error": format!("{e:#}")}));
    if let Some(message) = gb_core::file_access::denied() { result = json!({"status":"error","error":message}); }
    // The process that checked it, which may be newer than the one that kept it.
    result["engine"] = json!(ENGINE);
    result["seconds"] = json!(t.elapsed().as_secs_f64().round());
    write(&done, &result)
}

fn checked(dir: &Path) -> Result<Value> {
    let version = read(&dir.join("version.json"))?;
    let recipe = Recipe::from_value(serde_json::from_slice(&bytes(dir, &version)?)?)?;
    let options: Vec<String> = j::arr(&version, "options").iter().filter_map(|v| v.as_str().map(String::from)).collect();
    let export = dir.join("export");
    let mut opts = build_options(&Args::parse(&options))?;
    opts.checks = crate::checks::Plan::of(None, false)?;
    let built = write_build(&recipe, &opts, &export, None, true, false)?;
    let report = read(&delta::report_path(&export)?)?;
    let mut failures = delta::failures(&report);
    let inside = |p: &str| -> Result<String> { Ok(Path::new(p).strip_prefix(dir)?.display().to_string()) };
    let glb = built["glb"].as_str().context("the build names no GLB")?;
    let src = Source::from_glb(Path::new(glb), 0)?;
    let ra = RenderArgs { width: 800, height: 533, ..Default::default() };
    let tiles = ["side", "front", "three_quarter", "top"].iter().map(|v| Ok((v.to_string(), render_one(&src, v, None, 0.0, &ra)?))).collect::<Result<Vec<_>>>()?;
    let sheet = dir.join("sheet.png");
    contact_sheet(&tiles, 2, Some(&format!("{} {}", recipe.name(), version["id"].as_str().unwrap_or(""))))?.save(&sheet)?;
    let mut files = json!({"glb": inside(glb)?, "report": inside(built["report"].as_str().unwrap_or(""))?, "sheet": inside(&sheet.display().to_string())?,
        "sidecar": inside(&Path::new(glb).with_extension("asset.json").display().to_string())?});
    let before = baseline(dir)?;
    let mut held = Value::Null;
    if let Some(lock) = locked(dir, &version)? {
        let c = against_references(&lock, dir, &recipe, Path::new(glb), &report, before.as_ref().map(|b| b.0.as_path()))?;
        // Only what the references ask for can fail a version. A view that got worse is shown:
        // it may be a fair price for a better shape elsewhere.
        if c["checks"]["pass"] != true { failures.push(crate::reference::gate(&c)); }
        let worse: Vec<Value> = j::arr(&c, "findings").iter().filter(|f| ["reference.heldOutRegression", "reference.regression"].iter().any(|k| f["code"] == *k))
            .map(|f| {
                let overlay = j::arr(&c, "sources").iter().find(|s| s["id"] == f["source"])
                    .and_then(|s| s["overlay"].as_str()).and_then(|p| Path::new(p).strip_prefix(dir.join("reference")).ok())
                    .and_then(|p| p.file_name()).map(|n| format!("reference/{}", n.to_string_lossy()));
                json!({"view": f["source"], "heldOut": f["code"] == "reference.heldOutRegression", "detail": f["detail"], "overlay": overlay})
            }).collect();
        held = json!({"pass": c["checks"]["pass"], "worse": worse, "lockId": c["lockId"], "against": c["against"]["subject"], "views": c["sources"].as_array().into_iter().flatten()
            .map(|s| json!({"id": s["id"], "status": s["status"], "holdout": s["holdout"], "iou": s["metrics"]["iou"]})).collect::<Vec<_>>()});
        files["references"] = json!(LOCK);
        files["comparison"] = json!("reference/comparison.json");
        if gb_core::file_access::is_file(dir.join("reference/sheet.png")) { files["comparisonSheet"] = json!("reference/sheet.png"); }
    }
    let mut standard = version["standard"].clone();
    if let Some(folder) = standard["folder"].as_str() {
        // Only for looking at, so one that can't be drawn doesn't undo the check.
        match crate::project::compare(Path::new(folder), standard["sha256"].as_str().unwrap_or(""), &src, dir, &src.clip_names()) {
            Ok(_) => files["standard"] = json!("standard_comparison.png"),
            Err(e) => standard["unavailable"] = json!(format!("{e:#}")),
        }
    }
    let mut out = json!({"status": if report["gates"]["pass"] == true && failures.is_empty() { "passed" } else { "failed" }, "failures": failures, "files": files});
    if !held.is_null() { out["reference"] = held; }
    if !version["standardUnavailable"].is_null() { standard = json!({"unavailable": version["standardUnavailable"]}); }
    if !standard.is_null() { out["standard"] = standard; }
    for (k, file) in files.as_object().unwrap() { out["sha256"][k] = json!(sha(&gb_core::asset_io::read(&dir.join(file.as_str().unwrap()), artifact_limit(k))?)); }
    // The views that were compared with, even if someone changed the file since: then the version shows as damaged.
    if !files["references"].is_null() { out["sha256"]["references"] = version["referencesSha256"].clone(); }
    match before {
        Some((b, stale)) => {
            out["against"] = read(&b.join("version.json"))?["id"].clone();
            // An older engine's report may not say that it is complete.
            match delta::Checked::baseline(&b.join("export")) {
                Ok(earlier) => out["changes"] = delta::compare(&earlier, &delta::Checked::load(&export)?)?,
                Err(e) => out["changes"] = json!({"notCompared": format!("{e:#}")}),
            }
            // Checks that were changed say nothing about whether the creature got better.
            let asked = |r: &Value| r["anatomy"]["checks"].clone();
            if asked(&read(&b.join("recipe.json"))?) != asked(&recipe.0) { out["changes"]["anatomyChecksChanged"] = json!(true); }
            // Some of the difference may come from the engine, not the edit.
            if stale { out["changes"]["engineChanged"] = json!(true); }
        }
        None => {
            let count = |s: &str| j::arr(&report, "flags").iter().filter(|f| f["severity"] == s).count();
            out["changes"] = json!({"first": true, "flags": {"error": count("error"), "warning": count("warning"), "info": count("info")}});
        }
    }
    Ok(out)
}

/// The exported file against the views this version is held to, and what became
/// better or worse since the version before it. One held to other views, or to
/// none, is compared with these first.
fn against_references(lock: &Value, dir: &Path, recipe: &Recipe, glb: &Path, report: &Value, before: Option<&Path>) -> Result<Value> {
    use crate::reference::{compare, lock_id, CompareArgs, Owners, Subject};
    let measured = |r: &Value| r.get("restProportions").cloned();
    let again = format!("globberator reference compare --glb {} --lock {} --out DIR", glb.display(), dir.join(LOCK).display());
    let one = |glb: &Path, out: &Path, rest: Option<Value>, owners: Option<Owners>, prev: Option<&Value>| compare(lock, &Subject::from_glb(glb, 0)?, &CompareArgs {
        out: Some(out), against: prev, owners, measured: rest.as_ref().map(|p| (p, "the checked build, before export scaling")), reproduce: again.clone() });
    let earlier = match before {
        None => None,
        Some(b) => {
            let old = b.join("reference/comparison.json");
            let old = if gb_core::file_access::is_file(&old) { read(&old)? } else { Value::Null };
            if old["lockId"] == lock_id(lock).as_str() { Some(old) } else {
                let files = read(&b.join("check.json"))?["files"].take();
                let file = |k: &str| b.join(files[k].as_str().unwrap_or(""));
                Some(one(&file("glb"), &dir.join("reference_before"), measured(&read(&file("report"))?), None, None)?)
            }
        }
    };
    one(glb, &dir.join("reference"), measured(report), Some(Owners { recipe, asset: None, limits: Default::default() }), earlier.as_ref())
}

/// Start checking a version in a process of its own, which outlives this one.
fn spawn(dir: &Path) -> Result<()> {
    let log = gb_core::file_access::create(dir.join("check.log"))?;
    let mut c = std::process::Command::new(std::env::current_exe()?);
    gb_core::file_access::worker_command(&mut c)?;
    c.args(["keep", "--check"]).arg(dir).stdin(std::process::Stdio::null()).stdout(log.try_clone()?).stderr(log);
    // Ctrl-C in the terminal stops the editing command, not the check.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut child = c.spawn().context("could not start the check")?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// `keep RECIPE`: fix this version, then check it here (`--wait`) or behind you.
pub fn keep(recipe: &Path, a: &Args) -> Result<Value> {
    let (dir, new) = fix(recipe, a)?;
    let before = state(&dir)?;
    if new || matches!(before["check"].as_str(), Some("interrupted" | "error" | "damaged")) {
        if !new { let _ = gb_core::file_access::remove_file(dir.join("check.json")); }
        if a.flag("wait") { check(&dir)?; } else { spawn(&dir)?; }
    }
    let mut s = if a.flag("wait") { wait(&dir)? } else { state(&dir)? };
    if !new { s["alreadyKept"] = json!(true); }
    Ok(s)
}

fn wait(dir: &Path) -> Result<Value> {
    loop {
        let s = state(dir)?;
        if s["check"] != "pending" { return Ok(s); }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// `kept RECIPE`: where every kept version and the live recipe stand.
pub fn kept(recipe: &Path, a: &Args) -> Result<Value> {
    let root = folder(recipe, a.get("out"));
    // Nothing kept yet, so nothing to tell apart.
    let source = if gb_core::file_access::exists(&root) { source(recipe, &root)? } else { String::new() };
    let all = versions(&root, &source)?;
    if let Some(to) = a.get("deliver") { return deliver(recipe, &all, a.get("id"), Path::new(to), a); }
    let decide = ["reject", "override", "restore"].into_iter().filter(|k| a.flag(k)).collect::<Vec<_>>();
    ensure!(decide.len() < 2, "choose one of --reject, --override and --restore");
    if a.get("id").is_none() && decide.is_empty() {
        if a.flag("wait") { for v in &all { wait(v)?; } }
        let live = gb_core::file_access::read_data(recipe).map(|b| sha(&b)).unwrap_or_default();
        let (mut rows, mut at) = (vec![], Value::Null);
        for v in &all {
            let s = state(v)?;
            // An older engine's result says nothing about the recipe on this one.
            if read(&v.join("version.json"))?["recipeSha256"] == live.as_str() && !matches!(s["check"].as_str(), Some("stale" | "damaged")) { at = s["id"].clone(); }
            rows.push(json!({"id": s["id"], "note": s["note"], "check": s["check"], "finished": s["finished"], "decision": s["decision"]["is"], "problem": s["problem"],
                "failing": j::arr(&s, "failures").iter().map(|g| g["gate"].clone()).collect::<Vec<_>>()}));
        }
        let live = if at.is_null() { json!({"status": "unchecked", "why": "no current check covers it"}) } else { json!({"status": "kept", "id": at}) };
        return Ok(json!({"live": live, "versions": rows}));
    }
    let id = a.get("id").ok_or_else(|| anyhow!("name the version with --id"))?;
    let dir = &named(&all, id, recipe)?;
    let note = || a.get("note").filter(|n| !n.trim().is_empty());
    match decide.first().copied() {
        None => {}
        Some("reject") => write(&dir.join("decision.json"), &json!({"is": "rejected", "note": note(), "at": now()}))?,
        Some("override") => {
            let s = state(dir)?;
            ensure!(s["check"] == "failed", "only a version whose check failed can be overridden; {id} is {}", s["check"].as_str().unwrap_or(""));
            write(&dir.join("decision.json"), &json!({"is": "overridden", "note": note().ok_or_else(|| anyhow!("--override needs --note saying why the user accepts the failure"))?, "at": now()}))?;
        }
        _ => return restore(recipe, dir, &root),
    }
    if a.flag("wait") { wait(dir) } else { state(dir) }
}

fn named(all: &[PathBuf], id: &str, recipe: &Path) -> Result<PathBuf> {
    for v in all { if v.file_name().is_some_and(|n| n == id) || read(&v.join("version.json"))?["id"] == id { return Ok(v.clone()); } }
    bail!("no kept version {id} of {}; `kept {}` lists them", recipe.display(), recipe.display())
}

/// `kept RECIPE --deliver DIR`: the files that were checked, copied byte for
/// byte, with every clip on video at its real speed and a list of what is there.
fn deliver(recipe: &Path, all: &[PathBuf], id: Option<&str>, to: &Path, a: &Args) -> Result<Value> {
    ensure!(!["reject", "override", "restore"].iter().any(|k| a.flag(k)), "--deliver goes alone: decide on the version first");
    let dir = match id {
        Some(id) => named(all, id, recipe)?,
        None => {
            let live = sha(&gb_core::file_access::read_data(recipe).with_context(|| recipe.display().to_string())?);
            let same = |v: &&PathBuf| read(&v.join("version.json")).is_ok_and(|x| x["recipeSha256"] == live.as_str());
            all.iter().rev().find(same).cloned().with_context(|| format!("{} was edited since it was last kept; keep it first, or name a version with --id", recipe.display()))?
        }
    };
    let s = if a.flag("wait") { wait(&dir)? } else { state(&dir)? };
    let name = s["id"].as_str().unwrap_or("").to_string();
    ensure!(s["finished"] == true, "version {name} isn't finished: its check is {}{}. See `kept {} --id {name}`", s["check"].as_str().unwrap_or(""),
        if s["decision"]["is"] == "rejected" { " and it was rejected" } else { "" }, recipe.display());
    ensure!(!gb_core::file_access::exists(to) || gb_core::file_access::read_dir(to)?.next().is_none(), "{} already has something in it; choose a new folder", to.display());
    let (version, check) = (read(&dir.join("version.json"))?, read(&dir.join("check.json"))?);
    gb_core::file_access::create_dir_all(to)?;
    // The bytes that are hashed are the bytes that are written.
    let mut files = serde_json::Map::new();
    let mut put = |kind: &str, name: String, b: &[u8]| -> Result<()> {
        gb_core::file_access::write(to.join(&name), b)?;
        files.insert(kind.into(), json!({"file": name, "sha256": sha(b)}));
        Ok(())
    };
    put("recipe", "recipe.json".into(), &bytes(&dir, &version)?)?;
    for (kind, file) in check["files"].as_object().into_iter().flatten() {
        let from = dir.join(file.as_str().unwrap_or(""));
        let b = gb_core::asset_io::read(&from, artifact_limit(kind))?;
        ensure!(check["sha256"][kind] == sha(&b).as_str(), "{} was changed after it was checked", from.display());
        let name = match kind.as_str() { "references" => LOCK.into(), "comparison" => "reference.json".into(), "comparisonSheet" => "reference.png".into(), "standard" => "standard.png".into(), "sheet" => "sheet.png".into(),
            _ => from.file_name().unwrap().to_string_lossy().into_owned() };
        put(kind, name, &b)?;
    }
    let glb = to.join(files["glb"]["file"].as_str().unwrap());
    let src = Source::from_glb(&glb, 0)?;
    let clips = src.clip_names();
    let mut out = json!({"format": DELIVERY_FORMAT, "version": 1, "id": version["id"], "note": version["note"], "brief": a.get("brief"), "engine": version["engine"], "options": version["options"],
        "check": s["check"], "decision": s["decision"], "failures": check["failures"], "reference": check["reference"], "standard": check["standard"], "clips": clips});
    if !clips.is_empty() && !a.flag("no-video") {
        let mp4 = to.join("review.mp4");
        render_video(&src, &mp4, &clips, a.get("view").unwrap_or("three_quarter"), a.num("seconds")?.unwrap_or(3.0), 30.0, 960, 540, true)
            .context("the checked files are copied, but the video could not be made; use --no-video to deliver without it")?;
        let mut digest = Sha256::new();
        std::io::copy(&mut gb_core::file_access::open(&mp4)?, &mut digest)?;
        files.insert("video".into(), json!({"file": "review.mp4", "sha256": format!("{:x}",digest.finalize())}));
    }
    out["files"] = files.into();
    // Written last, so a delivery that stopped half way is never taken for a whole one.
    write(&to.join(DELIVERY), &out)?;
    out["folder"] = json!(to.display().to_string());
    for (_, f) in out["files"].as_object_mut().unwrap() { *f = json!(to.join(f["file"].as_str().unwrap()).display().to_string()); }
    out["sheet"] = out["files"]["sheet"].clone();
    Ok(out)
}

/// Put a version's exact bytes back in the live recipe. What was there is
/// saved first, and the version's own export is still its export.
fn restore(recipe: &Path, dir: &Path, root: &Path) -> Result<Value> {
    let text = bytes(dir, &read(&dir.join("version.json"))?)?;
    let mut saved = Value::Null;
    if let Ok(live) = gb_core::file_access::read_data(recipe) {
        if live != text {
            let to = root.join("replaced");
            gb_core::file_access::create_dir_all(&to)?;
            let to = to.join(format!("{}.json", &sha(&live)[..16]));
            replace(&to, &live)?;
            saved = json!(to.display().to_string());
        }
    }
    replace(recipe, &text)?;
    let mut s = state(dir)?;
    s["restored"] = json!(recipe.display().to_string());
    s["replacedRecipe"] = saved;
    Ok(s)
}
