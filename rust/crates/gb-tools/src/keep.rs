//! Keep one immutable export under an ID. Optional diagnostics belong to the
//! hash of that export, never to the live recipe. Delivery copies the saved
//! files without running a check or rebuilding them.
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
const OPTIONS: [&str; 10] = ["no-anim", "dense", "voxel", "smoothing", "clips", "lods", "texture", "texture-padding", "ao-rays", "sculpt"];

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

fn running_lock(dir:&Path,name:&str)->bool { matches!(gb_core::file_access::open(dir.join(name)).map(|f|f.try_lock_shared()),Ok(Err(TryLockError::WouldBlock))) }
fn running(dir:&Path)->bool {running_lock(dir,"check.lock")}

/// Whether the check was asked for so recently that it may not have the lock yet.
fn starting(dir: &Path) -> bool {
    ["check.log", "version.json", "request.json"].iter().filter_map(|f| gb_core::file_access::metadata(dir.join(f)).ok()?.modified().ok())
        .any(|t| t.elapsed().is_ok_and(|e| e < START))
}

/// What no longer matches the check of this version, if anything: its recipe
/// copy or a file the check wrote.
fn damage(dir: &Path, version: &Value, check: &Value) -> Option<String> {
    if let Err(e) = bytes(dir, version) { return Some(format!("{e:#}")); }
    for (k, file) in check["files"].as_object().into_iter().flatten() {
        let relative=Path::new(file.as_str().unwrap_or(""));
        if relative.as_os_str().is_empty() || !relative.components().all(|c|matches!(c,std::path::Component::Normal(_))) {
            return Some(format!("invalid saved path for {k}"));
        }
        let file = dir.join(relative);
        match gb_core::asset_io::read(&file, artifact_limit(k)) {
            Err(_) => return Some(format!("{} is missing", file.display())),
            Ok(b) if check["sha256"][k] != sha(&b).as_str() => return Some(format!("{} was changed after it was saved", file.display())),
            Ok(_) => {}
        }
    }
    None
}

fn artifact_damage(dir:&Path,version:&Value,a:&Value)->Option<String> {
    for k in ["glb","report","sheet","sidecar"] {
        if !a["files"][k].is_string() || !a["sha256"][k].is_string(){return Some(format!("saved artifact has no {k} or hash"));}
    }
    if let Err(e)=locked(dir,version){return Some(format!("{e:#}"));}
    damage(dir,version,a)
}

/// Artifact readiness and optional diagnostic status are independent.
pub fn state(dir: &Path) -> Result<Value> {
    let version = read(&dir.join("version.json"))?;
    let mut s = json!({"id":version["id"],"note":version["note"],"folder":dir.display().to_string(),"pass":null});
    if !version["references"].is_null() { s["references"] = json!(dir.join(LOCK).display().to_string()); }
    let decision = dir.join("decision.json");
    let decided = if gb_core::file_access::is_file(&decision) { read(&decision)? } else { Value::Null };
    if !decided.is_null() { s["decision"] = decided.clone(); }
    let artifact = dir.join("artifact.json");
    let mut ready = false;
    let mut status = String::from("not run");
    if !gb_core::file_access::is_file(&artifact) {
        status = (if gb_core::file_access::is_file(dir.join("check.json")) { "incompatible" }
            else if running_lock(dir,"artifact.lock") || starting(dir) { "pending" } else { "interrupted" }).into();
        if status == "incompatible" { s["problem"] = json!("this kept version predates immutable artifacts; keep the recipe again with this engine"); }
    } else {
        let a = read(&artifact)?;
        if a["status"] == "error" { status="error".into(); s["error"]=a["error"].clone(); }
        else if let Some(problem) = artifact_damage(dir,&version,&a) { status="damaged".into(); s["problem"]=json!(problem); }
        else {
            ready = a["status"]=="ready" && a["sha256"]["glb"].is_string();
            s["checks"] = a["checks"].clone();
            s["notRun"] = a["notRun"].clone();
            if !version["references"].is_null(){s["referenceStatus"]=json!("not run");}
            if !a["standard"].is_null() { s["standard"]=a["standard"].clone(); }
            for (k,file) in a["files"].as_object().into_iter().flatten() { s["files"][k]=json!(dir.join(file.as_str().unwrap_or("")).display().to_string()); }
            let c = if gb_core::file_access::is_file(dir.join("check.json")) { read(&dir.join("check.json"))? } else { Value::Null };
            let request = if gb_core::file_access::is_file(dir.join("request.json")) { read(&dir.join("request.json"))? } else { Value::Null };
            if !request.is_null() && (c.is_null() || c["request"] != request) {
                status=(if running(dir)||starting(dir) {"pending"}else{"interrupted"}).into();
            }
            if !c.is_null() && c["glbSha256"]==a["sha256"]["glb"] && c["engine"]==ENGINE {
                if let Some(problem)=damage(dir,&version,&c) {
                    // Measured evidence was edited: do not disclose a verdict
                    // from it. The separate export itself is still intact.
                    s["problem"]=json!(problem); status="stale".into();
                } else {
                    if c["request"]==request { status=c["status"].as_str().unwrap_or("error").into(); }
                    for k in ["against","changes","failures","reference","standard","error","seconds","checks","notRun","pass"] {
                        if !c[k].is_null() { s[k]=c[k].clone(); }
                    }
                    if c["reference"].is_object(){s["referenceStatus"]=json!("compared");}
                    for (k,file) in c["files"].as_object().into_iter().flatten() { s["files"][k]=json!(dir.join(file.as_str().unwrap_or("")).display().to_string()); }
                    for w in s.pointer_mut("/reference/worse").and_then(Value::as_array_mut).into_iter().flatten() {
                        if let Some(p)=w["overlay"].as_str() { w["overlay"]=json!(dir.join(p).display().to_string()); }
                    }
                }
            } else if !c.is_null() { status="stale".into(); s["problem"]=json!("the saved diagnostic evidence is from another engine or file; request named checks again"); }
        }
    }
    if matches!(status.as_str(),"pending"|"interrupted"|"error"|"stale") && s["pass"]!=false{s["pass"]=Value::Null;}
    s["check"]=json!(status);
    s["artifactReady"]=json!(ready);
    s["finished"]=json!(ready && decided["is"]!="rejected");
    Ok(s)
}

/// Only previously measured, unmodified evidence can serve as a baseline.
fn baseline(dir: &Path) -> Result<Option<PathBuf>> {
    let root=dir.parent().unwrap_or(Path::new(""));
    let source=read(&dir.join("version.json"))?["source"].as_str().unwrap_or("").to_string();
    for v in versions(root,&source)?.into_iter().rev().filter(|v|v.file_name()<dir.file_name()) {
        let s=state(&v)?;
        if s["finished"]==true && (s["files"]["checkReport"].is_string() || s["files"]["comparison"].is_string()) && s["check"]!="stale" { return Ok(Some(v)); }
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
    anyhow::ensure!(!a.flag("root-motion") && a.get("root-motion").is_none(), "{}", crate::actions::REMOVED_ROOT_MOTION);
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
        if same && !matches!(state(&v)?["check"].as_str(),Some("damaged"|"incompatible")) { return Ok((v, false)); }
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

fn settings(dir: &Path, version: &Value) -> Result<(Recipe, crate::BuildOptions)> {
    let recipe=Recipe::from_value(serde_json::from_slice(&bytes(dir,version)?)?)?;
    let options: Vec<String>=j::arr(version,"options").iter().filter_map(|v|v.as_str().map(String::from)).collect();
    Ok((recipe,build_options(&Args::parse(&options))?))
}

/// Requests printed for a kept artifact should measure that saved file,
/// not export another copy through the recipe check command.
fn kept_actions(mut rows: Value) -> Value {
    for r in rows.as_array_mut().into_iter().flatten() {
        let Some(check)=r["check"].as_str() else { continue };
        let missing=r["action"].as_str().is_some_and(|a|a.starts_with("build the named clip")) || r["reason"]=="clip not built";
        r["action"]=json!(if missing {format!("include the named clip when keeping it, then keep RECIPE --check {check}")} else {format!("keep RECIPE --check {check}")});
    }
    rows
}

/// Freeze a valid file and sheet exactly once, with no selected diagnostics.
fn export(dir: &Path) -> Result<Value> {
    let version=read(&dir.join("version.json"))?;
    let (recipe,mut opts)=settings(dir,&version)?;
    opts.checks=crate::checks::Plan::none();
    let built=write_build(&recipe,&opts,&dir.join("export"),None,false,false)?;
    let glb=Path::new(built["glb"].as_str().context("build names no GLB")?);
    let report=read(Path::new(built["report"].as_str().unwrap()))?;
    let data=gb_core::asset_io::read(glb,gb_core::asset_io::GLB_BYTES)?;
    let validity=crate::gates::check_some(&data,&recipe,&report["validation"],None,&[])?;
    ensure!(validity["pass"]==true,"invalid exported GLB: {}",validity["gates"]);
    let src=Source::from_glb(glb,0)?;
    let ra=RenderArgs{width:800,height:533,..Default::default()};
    let tiles=["side","front","three_quarter","top"].iter().map(|v|Ok((v.to_string(),render_one(&src,v,None,0.,&ra)?))).collect::<Result<Vec<_>>>()?;
    let sheet=dir.join("sheet.png");
    contact_sheet(&tiles,2,Some(&format!("{} {}",recipe.name(),version["id"].as_str().unwrap_or(""))))?.save(&sheet)?;
    let inside=|p:&Path|->Result<String>{Ok(p.strip_prefix(dir)?.display().to_string())};
    let mut files=json!({"glb":inside(glb)?,"report":inside(Path::new(built["report"].as_str().unwrap()))?,
        "sheet":"sheet.png","sidecar":inside(&glb.with_extension("asset.json"))?});
    if locked(dir,&version)?.is_some() { files["references"]=json!(LOCK); }
    let mut artifact=json!({"status":"ready","files":files,"checks":opts.checks.summary(|_|"not run"),
        "notRun":kept_actions(crate::cmd::unmeasured_intent(&recipe,&report,&opts.checks,&src.clip_names())),"standard":if version["standardUnavailable"].is_null(){version["standard"].clone()}else{json!({"unavailable":version["standardUnavailable"]})}});
    hash_files(dir,&mut artifact)?;
    Ok(artifact)
}
fn hash_files(dir:&Path, out:&mut Value)->Result<()> {
    for (k,file) in out["files"].as_object().cloned().unwrap_or_default() {
        out["sha256"][&k]=json!(sha(&gb_core::asset_io::read(&dir.join(file.as_str().unwrap_or("")),artifact_limit(&k))?));
    }
    Ok(())
}

fn acquire(dir:&Path,name:&str)->Result<std::fs::File> {
    let lock=gb_core::file_access::create(dir.join(name))?;
    loop {
        match lock.try_lock() {
            Ok(())=>return Ok(lock),
            Err(TryLockError::WouldBlock)=>std::thread::sleep(Duration::from_millis(50)),
            Err(TryLockError::Error(e))=>return Err(e.into()),
        }
    }
}

/// Private worker: only named diagnostics requested for this exact artifact.
pub fn check(dir:&Path)->Result<()> {
    let _lock=acquire(dir,"check.lock")?;
    check_locked(dir)
}
fn check_locked(dir:&Path)->Result<()> {
    let version=read(&dir.join("version.json"))?;
    let artifact=read(&dir.join("artifact.json"))?;
    ensure!(artifact["status"]=="ready" && artifact_damage(dir,&version,&artifact).is_none(),"saved artifact is missing or damaged; keep the recipe again");
    let request=read(&dir.join("request.json"))?;
    ensure!(request["glbSha256"]==artifact["sha256"]["glb"],"check request is for another saved file");
    let done=dir.join("check.json");
    if let Ok(old)=read(&done) {
        if old["request"]==request && old["engine"]==ENGINE && old["status"]!="error" && damage(dir,&version,&old).is_none() {return Ok(());}
    }
    let t=Instant::now();
    let mut out=checked(dir,&version,&artifact,&request).unwrap_or_else(|e|json!({"status":"error","error":format!("{e:#}")}));
    if let Some(message)=gb_core::file_access::denied(){out=json!({"status":"error","error":message});}
    ensure!(artifact_damage(dir,&version,&artifact).is_none(),"saved artifact changed during checks");
    out["request"]=request;
    out["glbSha256"]=artifact["sha256"]["glb"].clone();
    out["engine"]=json!(ENGINE);
    out["seconds"]=json!(t.elapsed().as_secs_f64().round());
    write(&done,&out)
}

fn checked(dir:&Path,version:&Value,artifact:&Value,request:&Value)->Result<Value>{
    ensure!(version["engine"]==ENGINE,"saved export is from another engine; keep the recipe again for new diagnostics");
    let (recipe,mut opts)=settings(dir,version)?;
    let file=|k:&str|dir.join(artifact["files"][k].as_str().unwrap_or(""));
    let glb=file("glb");
    let data=gb_core::asset_io::read(&glb,gb_core::asset_io::GLB_BYTES)?;
    ensure!(sha(&data)==artifact["sha256"]["glb"].as_str().unwrap_or(""),"saved GLB changed");
    let mut report=read(&file("report"))?;
    let src=Source::from_glb(&glb,0)?;
    let names=src.clip_names();
    let old=read(&dir.join("check.json")).ok().filter(|c|c["glbSha256"]==artifact["sha256"]["glb"]&&c["engine"]==ENGINE&&damage(dir,version,c).is_none());
    let mut selected:Vec<_>=j::arr(request,"checks").iter().filter_map(|v|v.as_str().map(String::from)).collect();
    let previously_built=old.as_ref().and_then(|c| {
        if !selected.iter().any(|n|n=="rebuild"){return None;}
        let report=read(&dir.join(c["files"]["checkReport"].as_str()?)).ok()?;
        let gate=j::arr(&report["gates"],"gates").iter().find(|g|g["gate"]=="deterministic build")?.clone();
        Some((gate,report["checks"]["rebuild"].clone()))
    });
    let before=baseline(dir)?;
    let mut out=json!({"status":"not run","pass":null,"checks":artifact["checks"],"notRun":artifact["notRun"],"failures":[],"files":{}});
    if !selected.is_empty() {
        if previously_built.is_some(){selected.retain(|n|n!="rebuild");}
        opts.checks=if selected.is_empty(){crate::checks::Plan::none()}else{crate::checks::Plan::of(Some(selected),false)?};
        let deferred_pieces=opts.checks.wants("pieces") && (report["connections"]["coverage"]["implied"]["status"]=="not run" || report["buriedCoverage"]=="not run");
        let dense=deferred_pieces || ["overlap","stretch","bend"].iter().any(|n|opts.checks.wants(n));
        let res=if dense {Some(crate::pipeline::saved_check_inputs(&recipe,&opts,data.clone(),report.clone())?)}else{None};
        if deferred_pieces { report=res.as_ref().expect("deferred pieces has inputs").report.clone(); }
        let mut summary=json!({});
        crate::cmd::measure_checks(&recipe,&opts,&glb,&data,&names,res.as_ref(),&mut report,&mut summary)?;
        if let Some((gate,mut result))=previously_built {
            if gate["pass"]==false {report["gates"]["pass"]=json!(false);}
            report["gates"]["gates"].as_array_mut().unwrap().push(gate);
            result["reused"]=json!("1 of 1");result["seconds"]=json!(0.);
            report["checks"]["rebuild"]=result;
        }
        report["notRun"]=kept_actions(report["notRun"].take());
        report["glb"]=json!(glb.file_name().unwrap().to_string_lossy());
        report["glbSha256"]=artifact["sha256"]["glb"].clone();
        let evidence=format!("export/checks-{}.report.json",&sha(request.to_string().as_bytes())[..16]);
        write(&dir.join(&evidence),&report)?;
        out["files"]["checkReport"]=json!(evidence);
        out["pass"]=report["gates"]["pass"].clone();
        out["status"]=json!(if out["pass"]==false {"failed"}else if out["pass"]==true{"passed"}else{"partial"});
        out["checks"]=report["checks"].clone();
        out["notRun"]=report["notRun"].clone();
        out["failures"]=json!(delta::failures(&report));
        if let Some(b)=&before {
            out["against"]=read(&b.join("version.json"))?["id"].clone();
            let old=state(b)?;
            out["changes"]=match old["files"]["checkReport"].as_str().map(|p|delta::Checked::baseline(Path::new(p))).transpose() {
                Ok(Some(earlier))=>delta::compare(&earlier,&delta::Checked::load(&dir.join(&evidence))?)?,
                Ok(None)=>json!({"notCompared":"earlier version has no recipe check evidence"}),
                Err(e)=>json!({"notCompared":format!("{e:#}")}),
            };
            if read(&b.join("recipe.json"))?["anatomy"]["checks"]!=recipe.0["anatomy"]["checks"] {out["changes"]["anatomyChecksChanged"]=json!(true);}
        } else {
            let count=|s:&str|j::arr(&report,"flags").iter().filter(|f|f["severity"]==s).count();
            out["changes"]=json!({"first":true,"flags":{"error":count("error"),"warning":count("warning"),"info":count("info")}});
        }
    }

    if request["references"]==true {
        if let Some(c)=old.as_ref().filter(|c|c["reference"].is_object()) {
            out["reference"]=c["reference"].clone();
            for k in ["comparison","comparisonSheet"] {if !c["files"][k].is_null(){out["files"][k]=c["files"][k].clone();}}
            if c["reference"]["pass"]==false {
                out["failures"].as_array_mut().unwrap().extend(j::arr(c,"failures").iter().filter(|g|g["gate"]=="reference").cloned());
                out["pass"]=json!(false);out["status"]=json!("failed");
            } else if out["status"]=="not run" {out["status"]=json!("partial");}
        } else if let Some(lock)=locked(dir,version)? {
            if out["status"]=="not run"{out["status"]=json!("partial");}
            let c=against_references(&lock,dir,&recipe,&glb,&report,before.as_deref())?;
            if c["checks"]["pass"]!=true {
                out["failures"].as_array_mut().unwrap().push(crate::reference::gate(&c));
                out["pass"]=json!(false); out["status"]=json!("failed");
            }
            let worse:Vec<Value>=j::arr(&c,"findings").iter().filter(|f|["reference.heldOutRegression","reference.regression"].iter().any(|k|f["code"]==*k)).map(|f|{
                let overlay=j::arr(&c,"sources").iter().find(|s|s["id"]==f["source"]).and_then(|s|s["overlay"].as_str())
                    .and_then(|p|Path::new(p).strip_prefix(dir.join("reference")).ok()).and_then(|p|p.file_name()).map(|n|format!("reference/{}",n.to_string_lossy()));
                json!({"view":f["source"],"heldOut":f["code"]=="reference.heldOutRegression","detail":f["detail"],"overlay":overlay})
            }).collect();
            out["reference"]=json!({"pass":c["checks"]["pass"],"worse":worse,"lockId":c["lockId"],"against":c["against"]["subject"],"views":j::arr(&c,"sources").iter().map(|s|json!({"id":s["id"],"status":s["status"],"holdout":s["holdout"],"iou":s["metrics"]["iou"]})).collect::<Vec<_>>()});
            out["files"]["comparison"]=json!("reference/comparison.json");
            if gb_core::file_access::is_file(dir.join("reference/sheet.png")){out["files"]["comparisonSheet"]=json!("reference/sheet.png");}
        }
    }
    if request["standard"]==true {
        if let Some(c)=old.as_ref().filter(|c|c["files"]["standard"].is_string()) {
            out["standard"]=c["standard"].clone();out["files"]["standard"]=c["files"]["standard"].clone();
        } else {
        let mut standard=version["standard"].clone();
        if let Some(folder)=standard["folder"].as_str() {
            match crate::project::compare(Path::new(folder),standard["sha256"].as_str().unwrap_or(""),&src,dir,&names) {
                Ok(_)=>out["files"]["standard"]=json!("standard_comparison.png"),
                Err(e)=>standard["unavailable"]=json!(format!("{e:#}")),
            }
        }
        out["standard"]=standard;
        }
    }
    hash_files(dir,&mut out)?;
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
            if old["lockId"] == lock_id(lock).as_str() { Some(old) } else { None }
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

/// Save the artifact now; only explicit named diagnostics may run later.
pub fn keep(recipe:&Path,a:&Args)->Result<Value>{
    let names=a.list("check").unwrap_or_default();
    if a.get("check").is_some(){
        ensure!(!names.is_empty(),"--check needs the names of checks; check --list shows them");
        crate::checks::Plan::of(Some(names.clone()),false)?;
    }
    let (dir,new)=fix(recipe,a)?;
    let artifact_path=dir.join("artifact.json");
    if !gb_core::file_access::is_file(&artifact_path) || read(&artifact_path)?["status"]=="error" {
        let _lock=acquire(&dir,"artifact.lock")?;
        if !gb_core::file_access::is_file(&artifact_path) || read(&artifact_path)?["status"]=="error" {
            match export(&dir) {
                Ok(artifact)=>write(&artifact_path,&artifact)?,
                Err(e)=>{write(&artifact_path,&json!({"status":"error","error":format!("{e:#}")}))?; return Err(e);}
            }
        }
    }
    let artifact=read(&artifact_path)?;
    let mut requested=false;
    if artifact["status"]=="ready" && (!names.is_empty() || a.get("references").is_some_and(|x|x!="none") || a.get("standard").is_some_and(|x|x!="none")) {
        let request_lock=acquire(&dir,"request.lock")?;
        let at=dir.join("request.json");
        let old=read(&at).unwrap_or(Value::Null);
        let mut all:std::collections::BTreeSet<String>=j::arr(&old,"checks").iter().filter_map(|v|v.as_str().map(String::from)).collect();
        all.extend(names.iter().cloned());
        let request=json!({"checks":all,"references":old["references"]==true || a.get("references").is_some_and(|x|x!="none"),
            "standard":old["standard"]==true || a.get("standard").is_some_and(|x|x!="none"),"glbSha256":artifact["sha256"]["glb"]});
        if old!=request{write(&at,&request)?;}
        let version=read(&dir.join("version.json"))?;
        let known=read(&dir.join("check.json")).ok().is_some_and(|c|c["request"]==request && c["engine"]==ENGINE && c["status"]!="error" && damage(&dir,&version,&c).is_none());
        drop(request_lock);
        requested=true;
        if !known {
            if a.flag("wait") || names.is_empty(){check(&dir)?;}else{spawn(&dir)?;}
        }
    }
    let mut s=if requested && a.flag("wait"){wait(&dir)?}else{state(&dir)?};
    if !new{s["alreadyKept"]=json!(true);}
    // Keep the full state and coverage in artifact/check files and in kept.
    // This return is only the answer to the current keep request.
    if let Some(o)=s.as_object_mut(){o.shift_remove("notRun");}
    if names.is_empty() {
        s["checks"]=json!("none requested");
    } else if let Some(checks)=s["checks"].as_object_mut(){
        checks.retain(|name,_|names.contains(name));
    }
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
            if read(&v.join("version.json"))?["recipeSha256"] == live.as_str() && s["artifactReady"]==true { at = s["id"].clone(); }
            rows.push(json!({"id": s["id"], "note": s["note"], "check": s["check"], "finished": s["finished"], "artifactReady":s["artifactReady"], "pass":s["pass"], "checks":s["checks"], "notRun":s["notRun"], "decision": s["decision"]["is"], "problem": s["problem"],
                "failing": j::arr(&s, "failures").iter().map(|g| g["gate"].clone()).collect::<Vec<_>>()}));
        }
        let live = if at.is_null() { json!({"status": "unchecked", "why": "no saved artifact covers it"}) } else { json!({"status": "kept", "id": at}) };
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
    ensure!(s["finished"] == true, "version {name} isn't ready to deliver: it is {}{}{}. See `kept {} --id {name}`", s["check"].as_str().unwrap_or(""),
        s["problem"].as_str().map(|p| format!(" ({p})")).unwrap_or_default(),
        if s["decision"]["is"] == "rejected" { " and it was rejected" } else { "" }, recipe.display());
    ensure!(!gb_core::file_access::exists(to) || gb_core::file_access::read_dir(to)?.next().is_none(), "{} already has something in it; choose a new folder", to.display());
    let (version, artifact) = (read(&dir.join("version.json"))?,read(&dir.join("artifact.json"))?);
    let checked=read(&dir.join("check.json")).unwrap_or(Value::Null);
    let mut check=artifact.clone();
    // Only evidence verified by state is copied; a stale result is not trusted.
    if s["check"]!="stale" && checked["glbSha256"]==artifact["sha256"]["glb"] && checked["engine"]==ENGINE && damage(&dir,&version,&checked).is_none() {
        for (k,v) in checked["files"].as_object().into_iter().flatten(){check["files"][k]=v.clone();check["sha256"][k]=checked["sha256"][k].clone();}
    }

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
        ensure!(check["sha256"][kind] == sha(&b).as_str(), "{} was changed after it was saved", from.display());
        let name = match kind.as_str() { "references" => LOCK.into(), "comparison" => "reference.json".into(), "comparisonSheet" => "reference.png".into(), "standard" => "standard.png".into(), "sheet" => "sheet.png".into(),
            _ => from.file_name().unwrap().to_string_lossy().into_owned() };
        put(kind, name, &b)?;
    }
    let glb = to.join(files["glb"]["file"].as_str().unwrap());
    let src = Source::from_glb(&glb, 0)?;
    let clips = src.clip_names();
    let mut out = json!({"format": DELIVERY_FORMAT, "version": 1, "id": version["id"], "note": version["note"], "brief": a.get("brief"), "engine": version["engine"], "options": version["options"],
        "artifactReady":s["artifactReady"],"check":s["check"],"pass":s["pass"],"checks":s["checks"],"notRun":s["notRun"],"decision":s["decision"],"failures":s["failures"],"reference":s["reference"],"referenceStatus":s["referenceStatus"],"standard":s["standard"],"clips":clips});
    if !clips.is_empty() && !a.flag("no-video") {
        let mp4 = to.join("review.mp4");
        render_video(&src, &mp4, &clips, a.get("view").unwrap_or("three_quarter"), a.num("seconds")?.unwrap_or(3.0), 30.0, 960, 540, true)
            .context("the kept files are copied, but the video could not be made; use --no-video to deliver without it")?;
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

// BEGIN RESULT FACTS
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "keep" | "kept" => &[
            ("gates", "Comparison of earlier/current evidence: newly failing, still failing or fixed measured gates; untested rules are not fixed."),
            ("pending", "Export or requested diagnostic has no current result and a worker is active or starting."),
            ("interrupted", "Export or current diagnostic result is missing and no active/starting worker can finish it."),
            ("stale", "Saved diagnostic evidence is from another engine/file or is damaged; no trusted verdict, even if the export remains ready."),
            ("notRun", "Unrequested applicable diagnostics and unmeasured authored intent; null pass is not pass."),
            ("artifactReady", "Valid immutable export with matching hashes, independent of optional checks."),
            ("finished", "Artifact ready and not rejected; valid artifacts can be delivered even with disclosed diagnostic failures."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
