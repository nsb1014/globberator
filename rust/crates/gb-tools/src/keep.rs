//! `keep`: fix one version of a recipe under an ID, then export and check that
//! copy while editing goes on. Results belong to the ID, never to the live file.
//!
//! Each writer has its own file, so none can overwrite another's:
//! `version.json` and `recipe.json` are written once, `check.json` by the
//! checking process and `decision.json` by the user's override or rejection.
use crate::cmd::{build_options, write_build, Args};
use crate::delta;
use crate::render::{render_one, RenderArgs, Source};
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::{json as j, Recipe};
use gb_render::contact_sheet;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long a check may take to start before it counts as interrupted.
const START: Duration = Duration::from_secs(15);
/// Build settings a kept version may fix. Anything else is refused.
const OPTIONS: [&str; 10] = ["no-anim", "dense", "root-motion", "voxel", "smoothing", "clips", "lods", "texture", "ao-rays", "sculpt"];

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
fn sha(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }
fn read(p: &Path) -> Result<Value> { serde_json::from_slice(&fs::read(p).with_context(|| p.display().to_string())?).with_context(|| format!("{} is not valid JSON", p.display())) }
/// Written whole or not at all, so a reader never sees half a file.
fn write(p: &Path, v: &Value) -> Result<()> { replace(p, (crate::jsfmt::pretty(v) + "\n").as_bytes()) }
fn replace(p: &Path, bytes: &[u8]) -> Result<()> {
    let mut name = p.file_name().context("no file name")?.to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = p.with_file_name(name);
    fs::write(&tmp, bytes).with_context(|| tmp.display().to_string())?;
    fs::rename(&tmp, p).with_context(|| p.display().to_string())
}

/// Where a recipe's kept versions live: beside it, unless told otherwise.
pub fn folder(recipe: &Path, out: Option<&str>) -> PathBuf {
    match out { Some(o) => PathBuf::from(o), None => recipe.parent().unwrap_or(Path::new("")).join("kept") }
}

fn versions(root: &Path) -> Result<Vec<PathBuf>> {
    if !root.exists() { return Ok(vec![]); }
    let mut all: Vec<PathBuf> = fs::read_dir(root).with_context(|| root.display().to_string())?.filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.join("version.json").is_file()).collect();
    all.sort();
    Ok(all)
}

/// The recipe bytes a version fixed, refused if anything changed them since.
fn bytes(dir: &Path, version: &Value) -> Result<Vec<u8>> {
    let b = fs::read(dir.join("recipe.json"))?;
    ensure!(version["recipeSha256"] == sha(&b).as_str(), "{} was edited after it was kept; keep the edit as a new version instead", dir.join("recipe.json").display());
    Ok(b)
}

fn running(dir: &Path) -> bool { matches!(File::open(dir.join("check.lock")).map(|f| f.try_lock_shared()), Ok(Err(TryLockError::WouldBlock))) }

/// Whether the check was asked for so recently that it may not have the lock yet.
fn starting(dir: &Path) -> bool {
    ["check.log", "version.json"].iter().filter_map(|f| fs::metadata(dir.join(f)).ok()?.modified().ok())
        .any(|t| t.elapsed().is_ok_and(|e| e < START))
}

/// One version as it stands: pending, passed, failed, error or interrupted,
/// and whether it is finished.
pub fn state(dir: &Path) -> Result<Value> {
    let version = read(&dir.join("version.json"))?;
    let check = dir.join("check.json");
    let mut s = json!({"id": version["id"], "note": version["note"], "folder": dir.display().to_string()});
    // Asked first: a check writes its result before it lets go of the lock.
    let running = running(dir);
    let status = if check.is_file() {
        let c = read(&check)?;
        for k in ["against", "changes", "failures", "error", "seconds"] { if !c[k].is_null() { s[k] = c[k].clone(); } }
        // Joined here, so they hold from whatever folder this is asked in.
        for (k, file) in c["files"].as_object().into_iter().flatten() { s["files"][k] = json!(dir.join(file.as_str().unwrap_or("")).display().to_string()); }
        c["status"].as_str().unwrap_or("error").to_string()
    } else if running || starting(dir) { "pending".into() } else { "interrupted".into() };
    let decision = dir.join("decision.json");
    let decided = if decision.is_file() { read(&decision)? } else { Value::Null };
    if !decided.is_null() { s["decision"] = decided.clone(); }
    s["check"] = json!(status);
    s["finished"] = json!(decided["is"] != "rejected" && (status == "passed" || status == "failed" && decided["is"] == "overridden"));
    Ok(s)
}

/// The newest finished version before `dir`, which its findings are read against.
fn baseline(dir: &Path) -> Result<Option<PathBuf>> {
    let root = dir.parent().unwrap_or(Path::new(""));
    for v in versions(root)?.into_iter().rev().filter(|v| v.file_name() < dir.file_name()) {
        if state(&v)?["finished"] == true { return Ok(Some(v)); }
    }
    Ok(None)
}

/// Fix the recipe's current bytes and build settings under a new ID. The same
/// bytes and settings give back the version they already have.
pub fn fix(recipe: &Path, a: &Args) -> Result<(PathBuf, bool)> {
    let text = fs::read(recipe).with_context(|| recipe.display().to_string())?;
    let value: Value = serde_json::from_slice(&text).with_context(|| format!("{} is not valid JSON", recipe.display()))?;
    Recipe::from_value(value)?;
    let mut options = vec![];
    for k in OPTIONS {
        if a.flag(k) { options.push(format!("--{k}")); }
        if let Some(v) = a.get(k) { options.extend([format!("--{k}"), v.to_string()]); }
    }
    build_options(&Args::parse(&options))?;
    let hash = sha(&text);
    let engine = env!("CARGO_PKG_VERSION");
    let root = folder(recipe, a.get("out"));
    for v in versions(&root)?.into_iter().rev() {
        let old = read(&v.join("version.json"))?;
        if old["recipeSha256"] == hash.as_str() && old["options"] == json!(options) && old["engine"] == engine { bytes(&v, &old)?; return Ok((v, false)); }
    }
    fs::create_dir_all(&root).with_context(|| root.display().to_string())?;
    let mut n = fs::read_dir(&root)?.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<usize>().ok()).max().unwrap_or(0) + 1;
    // Creating the folder claims the number, so two versions never share one.
    let dir = loop {
        let dir = root.join(format!("{n:04}"));
        match fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e).with_context(|| dir.display().to_string()),
        }
    };
    replace(&dir.join("recipe.json"), &text)?;
    let source = fs::canonicalize(recipe)?;
    write(&dir.join("version.json"), &json!({"id": format!("{n:04}-{}", &hash[..8]), "recipeSha256": hash, "options": options, "engine": engine,
        "source": source.display().to_string(), "note": a.get("note"), "created": now()}))?;
    Ok((dir, true))
}

/// Export and check one fixed version, and write its result.
pub fn check(dir: &Path) -> Result<()> {
    let lock = File::create(dir.join("check.lock"))?;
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
    if done.is_file() && read(&done)?["status"] != "error" { return Ok(()); }
    let t = Instant::now();
    let mut result = checked(dir).unwrap_or_else(|e| json!({"status": "error", "error": format!("{e:#}")}));
    result["seconds"] = json!(t.elapsed().as_secs_f64().round());
    write(&done, &result)
}

fn checked(dir: &Path) -> Result<Value> {
    let version = read(&dir.join("version.json"))?;
    let recipe = Recipe::from_value(serde_json::from_slice(&bytes(dir, &version)?)?)?;
    let options: Vec<String> = j::arr(&version, "options").iter().filter_map(|v| v.as_str().map(String::from)).collect();
    let export = dir.join("export");
    let built = write_build(&recipe, &build_options(&Args::parse(&options))?, &export, None, true, false)?;
    let report = read(&delta::report_path(&export)?)?;
    let failures = delta::failures(&report);
    let inside = |p: &str| -> Result<String> { Ok(Path::new(p).strip_prefix(dir)?.display().to_string()) };
    let glb = built["glb"].as_str().context("the build names no GLB")?;
    let src = Source::from_glb(Path::new(glb), 0)?;
    let ra = RenderArgs { width: 800, height: 533, ..Default::default() };
    let tiles = ["side", "front", "three_quarter", "top"].iter().map(|v| Ok((v.to_string(), render_one(&src, v, None, 0.0, &ra)?))).collect::<Result<Vec<_>>>()?;
    let sheet = dir.join("sheet.png");
    contact_sheet(&tiles, 2, Some(&format!("{} {}", recipe.name(), version["id"].as_str().unwrap_or("")))).save(&sheet)?;
    let mut out = json!({"status": if report["gates"]["pass"] == true { "passed" } else { "failed" }, "failures": failures,
        "files": {"glb": inside(glb)?, "report": inside(built["report"].as_str().unwrap_or(""))?, "sheet": inside(&sheet.display().to_string())?}});
    match baseline(dir)? {
        Some(b) => {
            out["against"] = read(&b.join("version.json"))?["id"].clone();
            out["changes"] = delta::compare(&delta::Checked::load(&b.join("export"))?, &delta::Checked::load(&export)?)?;
        }
        None => {
            let count = |s: &str| j::arr(&report, "flags").iter().filter(|f| f["severity"] == s).count();
            out["changes"] = json!({"first": true, "flags": {"error": count("error"), "warning": count("warning"), "info": count("info")}});
        }
    }
    Ok(out)
}

/// Start checking a version in a process of its own, which outlives this one.
fn spawn(dir: &Path) -> Result<()> {
    let log = File::create(dir.join("check.log"))?;
    let mut c = std::process::Command::new(std::env::current_exe()?);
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
    if new || matches!(before["check"].as_str(), Some("interrupted" | "error")) {
        if !new { let _ = fs::remove_file(dir.join("check.json")); }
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
    let all = versions(&root)?;
    let decide = ["reject", "override", "restore"].into_iter().filter(|k| a.flag(k)).collect::<Vec<_>>();
    ensure!(decide.len() < 2, "choose one of --reject, --override and --restore");
    if a.get("id").is_none() && decide.is_empty() {
        if a.flag("wait") { for v in &all { wait(v)?; } }
        let live = fs::read(recipe).map(|b| sha(&b)).unwrap_or_default();
        let (mut rows, mut at) = (vec![], Value::Null);
        for v in &all {
            let s = state(v)?;
            if read(&v.join("version.json"))?["recipeSha256"] == live.as_str() { at = s["id"].clone(); }
            rows.push(json!({"id": s["id"], "note": s["note"], "check": s["check"], "finished": s["finished"], "decision": s["decision"]["is"],
                "failing": j::arr(&s, "failures").iter().map(|g| g["gate"].clone()).collect::<Vec<_>>()}));
        }
        let live = if at.is_null() { json!({"status": "unchecked", "why": "it differs from every kept version"}) } else { json!({"status": "kept", "id": at}) };
        return Ok(json!({"live": live, "versions": rows}));
    }
    let id = a.get("id").ok_or_else(|| anyhow!("name the version with --id"))?;
    let mut found = vec![];
    for v in &all { let full = read(&v.join("version.json"))?["id"].clone(); if full == id || v.file_name().is_some_and(|n| n == id) { found.push(v.clone()); } }
    let dir = match &found[..] { [d] => d, _ => bail!("no kept version {id} in {}", root.display()) };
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

/// Put a version's exact bytes back in the live recipe. What was there is
/// saved first, and the version's own export is still its export.
fn restore(recipe: &Path, dir: &Path, root: &Path) -> Result<Value> {
    let text = bytes(dir, &read(&dir.join("version.json"))?)?;
    let mut saved = Value::Null;
    if let Ok(live) = fs::read(recipe) {
        if live != text {
            let to = root.join("replaced");
            fs::create_dir_all(&to)?;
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
