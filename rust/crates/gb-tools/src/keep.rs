//! Keep one immutable export under an ID. Explicit comparison images belong
//! to that export's hash. Delivery copies the saved files without rebuilding.
use crate::cmd::{build_options, write_build, Args};
use crate::render::{render_one, render_video, RenderArgs, Source};
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::{json as j, Recipe};
use gb_render::contact_sheet;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::TryLockError;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Grace period for a newly fixed version to acquire its artifact lock.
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
    ensure!(version["recipeSha256"] == sha(&b).as_str(), gb_core::diagnostic::Diagnostic::error("keep.recipeChanged",version["id"].as_str().unwrap_or("version"),"/recipeSha256","kept recipe was changed",Some(json!(sha(&b))),json!({"const":version["recipeSha256"]})));
    Ok(b)
}

/// The views a version fixed, refused if anything changed them since.
fn locked(dir: &Path, version: &Value) -> Result<Option<Value>> {
    if version["references"].is_null() { return Ok(None); }
    let file = dir.join(LOCK);
    let b = gb_core::file_access::read_data(&file).with_context(|| file.display().to_string())?;
    ensure!(version["referencesSha256"] == sha(&b).as_str(), gb_core::diagnostic::Diagnostic::error("keep.referencesChanged",version["id"].as_str().unwrap_or("version"),"/referencesSha256","kept references were changed",Some(json!(sha(&b))),json!({"const":version["referencesSha256"]})));
    Ok(Some(serde_json::from_slice(&b)?))
}

fn running_lock(dir:&Path,name:&str)->bool { matches!(gb_core::file_access::open(dir.join(name)).map(|f|f.try_lock_shared()),Ok(Err(TryLockError::WouldBlock))) }

/// Whether a newly fixed version may not have acquired its artifact lock yet.
fn starting(dir: &Path) -> bool {
    gb_core::file_access::metadata(dir.join("version.json")).ok().and_then(|m|m.modified().ok())
        .is_some_and(|t|t.elapsed().is_ok_and(|e|e < START))
}

/// What no longer matches the immutable artifact or comparison evidence.
fn damage(dir: &Path, version: &Value, manifest: &Value) -> Option<String> {
    if let Err(e) = bytes(dir, version) { return Some(format!("{e:#}")); }
    for (k, file) in manifest["files"].as_object().into_iter().flatten() {
        let relative=Path::new(file.as_str().unwrap_or(""));
        if relative.as_os_str().is_empty() || !relative.components().all(|c|matches!(c,std::path::Component::Normal(_))) {
            return Some(format!("invalid saved path for {k}"));
        }
        let file = dir.join(relative);
        match gb_core::asset_io::read(&file, artifact_limit(k)) {
            Err(_) => return Some(format!("{} is missing", file.display())),
            Ok(b) if manifest["sha256"][k] != sha(&b).as_str() => return Some(format!("{} was changed after it was saved", file.display())),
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

/// Explicit comparisons are evidence for this saved file only. Old
/// check.json/request.json files remain historical and are never surfaced as
/// current approval, nor copied into a new delivery.
fn review_for(dir:&Path,version:&Value,artifact:&Value)->Option<Value> {
    let review=read(&dir.join("review.json")).ok()?;
    let reference_present = !review["reference"].is_object() ||
        (review["files"]["comparison"].is_string() && review["sha256"]["comparison"].is_string());
    // A comparison manifest can never shadow the artifact's GLB, recipe,
    // report or other immutable file names during state/delivery assembly.
    let allowed=review["files"].as_object().is_some_and(|files|files.keys().all(|k|
        matches!(k.as_str(),"comparison"|"comparisonSheet"|"standard") ||
        ["comparisonOverlay","standardClip"].into_iter().any(|p|k.strip_prefix(p).is_some_and(|n|!n.is_empty()&&n.bytes().all(|b|b.is_ascii_digit())))));
    (allowed && reference_present && review["glbSha256"]==artifact["sha256"]["glb"] && review["engine"]==ENGINE &&
        damage(dir,version,&review).is_none()).then_some(review)
}

/// Whether this immutable artifact can be delivered; not an artistic verdict.
pub fn state(dir: &Path) -> Result<Value> {
    let version = read(&dir.join("version.json"))?;
    let mut s = json!({"id":version["id"],"note":version["note"],"folder":dir.display().to_string()});
    if !version["references"].is_null() { s["references"] = json!(dir.join(LOCK).display().to_string()); }
    let decision = dir.join("decision.json");
    let decided = if gb_core::file_access::is_file(&decision) { read(&decision)? } else { Value::Null };
    // Only an explicit rejection controls deliverability. Historical override
    // records are retained on disk, but are not current approval.
    let rejected=decided["is"]=="rejected";
    if rejected { s["decision"] = decided; }
    let artifact = dir.join("artifact.json");
    let mut ready = false;
    let status;
    if !gb_core::file_access::is_file(&artifact) {
        status = if gb_core::file_access::is_file(dir.join("check.json")) { "incompatible" }
            else if running_lock(dir,"artifact.lock") || starting(dir) { "pending" } else { "interrupted" };
        if status == "incompatible" { s["problem"] = json!("this kept version predates immutable artifacts; keep the recipe again with this engine"); }
    } else {
        let a = read(&artifact)?;
        if a["status"] == "error" { status="error"; s["error"]=a["error"].clone(); }
        else if let Some(problem) = artifact_damage(dir,&version,&a) { status="damaged"; s["problem"]=json!(problem); }
        else {
            ready = a["status"]=="ready" && a["sha256"]["glb"].is_string();
            status=if ready {"ready"}else{"interrupted"};
            if !version["references"].is_null(){s["referenceStatus"]=json!("not compared");}
            if !a["standard"].is_null() { s["standard"]=a["standard"].clone(); }
            for (k,file) in a["files"].as_object().into_iter().flatten() { s["files"][k]=json!(dir.join(file.as_str().unwrap_or("")).display().to_string()); }
            if let Some(r)=review_for(dir,&version,&a) {
                for k in ["reference","standard"] { if !r[k].is_null() { s[k]=r[k].clone(); } }
                if r["reference"].is_object() { s["referenceStatus"]=json!("compared"); }
                for (k,file) in r["files"].as_object().into_iter().flatten() { s["files"][k]=json!(dir.join(file.as_str().unwrap_or("")).display().to_string()); }
                for w in s.pointer_mut("/reference/worse").and_then(Value::as_array_mut).into_iter().flatten() {
                    if let Some(p)=w["overlay"].as_str() { w["overlay"]=json!(dir.join(p).display().to_string()); }
                }
                if let Some(sheet)=s["files"]["standard"].as_str().map(String::from) { s["standard"]["contactSheet"]=json!(sheet); }
                for strip in s.pointer_mut("/standard/strips").and_then(Value::as_array_mut).into_iter().flatten() {
                    if let Some(p)=strip["file"].as_str() { strip["file"]=json!(dir.join(p).display().to_string()); }
                }
            } else if gb_core::file_access::is_file(dir.join("review.json")) {
                s["reviewProblem"]=json!("saved comparison evidence does not match this file or engine; request the comparison again");
            }
        }
    }
    s["artifactStatus"]=json!(status);
    s["artifactReady"]=json!(ready);
    s["finished"]=json!(ready && !rejected);
    Ok(s)
}

/// A previous unmodified comparison under the same lock may be a baseline.
fn baseline(dir: &Path, lock: &Value) -> Result<Option<PathBuf>> {
    let root=dir.parent().unwrap_or(Path::new(""));
    let source=read(&dir.join("version.json"))?["source"].as_str().unwrap_or("").to_string();
    let lock_id=crate::reference::lock_id(lock);
    for v in versions(root,&source)?.into_iter().rev().filter(|v|v.file_name()<dir.file_name()) {
        let s=state(&v)?;
        if s["finished"]==true && s["reference"]["lockId"]==lock_id.as_str() && s["files"]["comparison"].is_string() {
            return Ok(Some(v));
        }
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
    anyhow::ensure!(!a.flag("root-motion") && a.get("root-motion").is_none(), gb_core::diagnostic::Diagnostic::error("argument.removedOption","keep","--root-motion",crate::actions::REMOVED_ROOT_MOTION,Some(a.get("root-motion").map_or(json!(true),|v|json!(v))),json!({"notSupported":true})));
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
        if same && !matches!(state(&v)?["artifactStatus"].as_str(),Some("damaged"|"incompatible")) { return Ok((v, false)); }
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

/// Freeze a valid file and rest sheet exactly once.
fn export(dir: &Path) -> Result<Value> {
    let version=read(&dir.join("version.json"))?;
    let (recipe,opts)=settings(dir,&version)?;
    let built=write_build(&recipe,&opts,&dir.join("export"),None,false)?;
    let glb=Path::new(built["glb"].as_str().context("build names no GLB")?);
    let report=read(Path::new(built["report"].as_str().unwrap()))?;
    // write_build already validated the native export before writing it.
    crate::validate::ensure_valid(&report["validation"])?;
    let src=Source::from_glb(glb,0)?;
    let ra=RenderArgs{width:800,height:533,..Default::default()};
    let tiles=["side","front","three_quarter","top"].iter().map(|v|Ok((v.to_string(),render_one(&src,v,None,0.,&ra)?))).collect::<Result<Vec<_>>>()?;
    let sheet=dir.join("sheet.png");
    contact_sheet(&tiles,2,Some(&format!("{} {}",recipe.name(),version["id"].as_str().unwrap_or(""))))?.save(&sheet)?;
    let inside=|p:&Path|->Result<String>{Ok(p.strip_prefix(dir)?.display().to_string())};
    let mut files=json!({"glb":inside(glb)?,"report":inside(Path::new(built["report"].as_str().unwrap()))?,
        "sheet":"sheet.png","sidecar":inside(&glb.with_extension("asset.json"))?});
    if locked(dir,&version)?.is_some() { files["references"]=json!(LOCK); }
    let mut artifact=json!({"status":"ready","files":files,
        "standard":if version["standardUnavailable"].is_null(){version["standard"].clone()}else{json!({"unavailable":version["standardUnavailable"]})}});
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

/// Measure only the two explicitly selected visual comparisons, synchronously.
/// Their evidence is tied to exact saved bytes and independent of readiness.
fn review(dir:&Path, want_reference:bool, want_standard:bool)->Result<()> {
    let _lock=acquire(dir,"review.lock")?;
    let version=read(&dir.join("version.json"))?;
    let artifact=read(&dir.join("artifact.json"))?;
    ensure!(artifact["status"]=="ready" && artifact_damage(dir,&version,&artifact).is_none(),
        "saved artifact is missing or damaged; keep the recipe again");
    let mut out=review_for(dir,&version,&artifact).unwrap_or_else(||json!({
        "glbSha256":artifact["sha256"]["glb"],"engine":ENGINE,"files":{}}));
    // A repeated explicit request for the identical immutable artifact and
    // pinned reference/standard can return the same intact evidence.
    let reference_needed=want_reference && !out["reference"].is_object();
    let standard_needed=want_standard && !out["files"]["standard"].is_string();
    if !reference_needed && !standard_needed { return Ok(()); }
    let file=|k:&str|dir.join(artifact["files"][k].as_str().unwrap_or(""));
    let glb=file("glb");
    let relative=|p:&str|->Result<String>{
        Ok(Path::new(p).strip_prefix(dir)?.display().to_string())
    };
    if reference_needed {
        if let Some(lock)=locked(dir,&version)? {
            let (recipe,_)=settings(dir,&version)?;
            let report=read(&file("report"))?;
            let before=baseline(dir,&lock)?;
            let c=against_references(&lock,dir,&recipe,&glb,&report,before.as_deref())?;
            let worse:Vec<Value>=j::arr(&c,"findings").iter().filter(|f|["reference.heldOutRegression","reference.regression"].iter().any(|k|f["code"]==*k)).map(|f|{
                let overlay=j::arr(&c,"sources").iter().find(|s|s["id"]==f["source"]).and_then(|s|s["overlay"].as_str())
                    .and_then(|p|relative(p).ok());
                json!({"view":f["source"],"heldOut":f["code"]=="reference.heldOutRegression","detail":f["detail"],"overlay":overlay})
            }).collect();
            for (i,w) in worse.iter().enumerate(){
                if let Some(p)=w["overlay"].as_str(){out["files"][format!("comparisonOverlay{i}")]=json!(p);}
            }
            out["reference"]=json!({"worse":worse,"lockId":c["lockId"],"against":c["against"]["subject"],
                "views":j::arr(&c,"sources").iter().map(|s|json!({"id":s["id"],"status":s["status"],"holdout":s["holdout"],"iou":s["metrics"]["iou"]})).collect::<Vec<_>>()});
            out["files"]["comparison"]=json!("reference/comparison.json");
            if gb_core::file_access::is_file(dir.join("reference/sheet.png")){out["files"]["comparisonSheet"]=json!("reference/sheet.png");}
        }
    }
    if standard_needed {
        let mut standard=version["standard"].clone();
        if let Some(folder)=standard["folder"].as_str() {
            let src=Source::from_glb(&glb,0)?;
            match crate::project::compare(Path::new(folder),standard["sha256"].as_str().unwrap_or(""),&src,dir,&src.clip_names()) {
                Ok(report)=>{
                    out["files"]["standard"]=json!("standard_comparison.png");
                    let mut strips=vec![];
                    for (i,strip) in j::arr(&report,"strips").iter().enumerate() {
                        if let Some(p)=strip["file"].as_str() {
                            let p=relative(p)?;
                            out["files"][format!("standardClip{i}")]=json!(p);
                            strips.push(json!({"clip":strip["clip"],"file":p}));
                        }
                    }
                    standard["strips"]=json!(strips);
                    standard["unmatchedClips"]=report["unmatchedClips"].clone();
                    standard["standardOnly"]=report["standardOnly"].clone();
                }
                Err(e)=>standard["unavailable"]=json!(format!("{e:#}")),
            }
        }
        out["standard"]=standard;
    }
    if let Some(diagnostic)=gb_core::file_access::denied(){return Err(diagnostic.into());}
    hash_files(dir,&mut out)?;
    ensure!(artifact_damage(dir,&version,&artifact).is_none(),"saved artifact changed during comparison");
    write(&dir.join("review.json"),&out)
}

/// The exported file against the views this version is held to, and what became
/// better or worse since the version before it. One held to other views, or to
/// none, is compared with these first.
fn against_references(lock: &Value, dir: &Path, recipe: &Recipe, glb: &Path, report: &Value, before: Option<&Path>) -> Result<Value> {
    use crate::reference::{compare, lock_id, CompareArgs, Owners, Subject};
    let measured = |r: &Value| r.get("restProportions").cloned();
    let again = format!("globberator reference compare --glb {} --lock {} --out DIR", glb.display(), dir.join(LOCK).display());
    let one = |glb: &Path, out: &Path, rest: Option<Value>, owners: Option<Owners>, prev: Option<&Value>| compare(lock, &Subject::from_glb(glb, 0)?, &CompareArgs {
        out: Some(out), against: prev, owners, measured: rest.as_ref().map(|p| (p, "the saved build, before export scaling")), reproduce: again.clone() });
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

/// Save the immutable artifact and only explicitly requested visual evidence.
pub fn keep(recipe:&Path,a:&Args)->Result<Value>{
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
    let want_reference=a.get("references").is_some_and(|x|x!="none");
    let want_standard=a.get("standard").is_some_and(|x|x!="none");
    if want_reference || want_standard { review(&dir,want_reference,want_standard)?; }
    let mut s=state(&dir)?;
    if !new{s["alreadyKept"]=json!(true);}
    Ok(s)
}

/// `kept RECIPE`: where every kept version and the live recipe stand.
pub fn kept(recipe: &Path, a: &Args) -> Result<Value> {
    let root = folder(recipe, a.get("out"));
    // Nothing kept yet, so nothing to tell apart.
    let source = if gb_core::file_access::exists(&root) { source(recipe, &root)? } else { String::new() };
    let all = versions(&root, &source)?;
    if let Some(to) = a.get("deliver") { return deliver(recipe, &all, a.get("id"), Path::new(to), a); }
    let decide = ["reject", "restore"].into_iter().filter(|k| a.flag(k)).collect::<Vec<_>>();
    ensure!(decide.len() < 2, gb_core::diagnostic::Diagnostic::error("keep.conflictingDecision","kept","--reject","conflicting decision flags",Some(json!({"reject":true,"restore":true})),json!({"maxProperties":1})));
    if a.get("id").is_none() && decide.is_empty() {
        let live = gb_core::file_access::read_data(recipe).map(|b| sha(&b)).unwrap_or_default();
        let (mut rows, mut at) = (vec![], Value::Null);
        for v in &all {
            let s = state(v)?;
            // A saved version identifies the exact recipe bytes it holds.
            if read(&v.join("version.json"))?["recipeSha256"] == live.as_str() && s["artifactReady"]==true { at = s["id"].clone(); }
            rows.push(json!({"id":s["id"],"note":s["note"],"artifactStatus":s["artifactStatus"],
                "finished":s["finished"],"artifactReady":s["artifactReady"],"decision":s["decision"]["is"],"problem":s["problem"]}));
        }
        let live = if at.is_null() { json!({"status": "not kept", "why": "no saved artifact covers it"}) } else { json!({"status": "kept", "id": at}) };
        return Ok(json!({"live": live, "versions": rows}));
    }
    let id = a.get("id").ok_or_else(|| anyhow!("name the version with --id"))?;
    let dir = &named(&all, id, recipe)?;
    let note = || a.get("note").filter(|n| !n.trim().is_empty());
    match decide.first().copied() {
        None => {}
        Some("reject") => write(&dir.join("decision.json"), &json!({"is": "rejected", "note": note(), "at": now()}))?,
        _ => return restore(recipe, dir, &root),
    }
    state(dir)
}

fn named(all: &[PathBuf], id: &str, recipe: &Path) -> Result<PathBuf> {
    for v in all { if v.file_name().is_some_and(|n| n == id) || read(&v.join("version.json"))?["id"] == id { return Ok(v.clone()); } }
    bail!(gb_core::diagnostic::Diagnostic::error("keep.unknownVersion",id,"--id",format!("unknown kept version for {}",recipe.display()),Some(json!(id)),json!({"relation":"id belongs to recipe"})))
}

/// `kept RECIPE --deliver DIR`: copy immutable saved files byte for byte,
/// with every clip on video at its real speed and a list of what is there.
fn deliver(recipe: &Path, all: &[PathBuf], id: Option<&str>, to: &Path, a: &Args) -> Result<Value> {
    ensure!(!["reject", "restore"].iter().any(|k| a.flag(k)), gb_core::diagnostic::Diagnostic::error("keep.conflictingDelivery","kept","--deliver","delivery cannot be combined with decision",Some(json!({"reject":a.flag("reject"),"restore":a.flag("restore")})),json!({"reject":{"const":false},"restore":{"const":false}})));
    let dir = match id {
        Some(id) => named(all, id, recipe)?,
        None => {
            let live = sha(&gb_core::file_access::read_data(recipe).with_context(|| recipe.display().to_string())?);
            let same = |v: &&PathBuf| read(&v.join("version.json")).is_ok_and(|x| x["recipeSha256"] == live.as_str());
            all.iter().rev().find(same).cloned().ok_or_else(||gb_core::diagnostic::Diagnostic::error("keep.notKept","kept","/recipeSha256","live recipe is not kept",Some(json!(live)),json!({"relation":"matches a kept version"})))?
        }
    };
    let s = state(&dir)?;
    let name = s["id"].as_str().unwrap_or("").to_string();
    ensure!(s["finished"] == true, gb_core::diagnostic::Diagnostic::error("keep.notReady",&name,"--id","version not ready to deliver",Some(json!({"artifactStatus":s["artifactStatus"],"problem":s["problem"],"decision":s["decision"],"finished":s["finished"]})),json!({"finished":{"const":true}})));
    ensure!(!gb_core::file_access::exists(to) || gb_core::file_access::read_dir(to)?.next().is_none(), gb_core::diagnostic::Diagnostic::error("keep.destinationNotEmpty",&name,"--deliver","destination is not empty",Some(json!(to)),json!({"relation":"destination absent or empty"})));
    let (version, artifact) = (read(&dir.join("version.json"))?,read(&dir.join("artifact.json"))?);
    let mut manifest=artifact.clone();
    // Historical check reports are not part of a current delivery. Only
    // explicit, intact comparison evidence for the saved bytes is included.
    if let Some(files)=manifest["files"].as_object_mut(){files.retain(|k,_|matches!(k.as_str(),"glb"|"report"|"sheet"|"sidecar"|"references"));}
    if let Some(review)=review_for(&dir,&version,&artifact) {
        for (k,v) in review["files"].as_object().into_iter().flatten(){
            manifest["files"][k]=v.clone();manifest["sha256"][k]=review["sha256"][k].clone();
        }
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
    for (kind, file) in manifest["files"].as_object().into_iter().flatten() {
        let from = dir.join(file.as_str().unwrap_or(""));
        let b = gb_core::asset_io::read(&from, artifact_limit(kind))?;
        ensure!(manifest["sha256"][kind] == sha(&b).as_str(), gb_core::diagnostic::Diagnostic::error("keep.artifactChanged",&name,format!("/sha256/{}",gb_core::diagnostic::pointer(kind)),"saved artifact changed",Some(json!(sha(&b))),json!({"const":manifest["sha256"][kind]})));
        let name = match kind.as_str() { "references" => LOCK.into(), "comparison" => "reference.json".into(), "comparisonSheet" => "reference.png".into(), "standard" => "standard.png".into(), "sheet" => "sheet.png".into(),
            k if k.starts_with("comparisonOverlay") => format!("reference_overlay_{}.png",&k["comparisonOverlay".len()..]),
            _ => from.file_name().unwrap().to_string_lossy().into_owned() };
        put(kind, name, &b)?;
    }
    let glb = to.join(files["glb"]["file"].as_str().unwrap());
    let src = Source::from_glb(&glb, 0)?;
    let clips = src.clip_names();
    let mut out = json!({"format": DELIVERY_FORMAT, "version": 1, "id": version["id"], "note": version["note"], "brief": a.get("brief"), "engine": version["engine"], "options": version["options"],
        "artifactReady":s["artifactReady"],"artifactStatus":s["artifactStatus"],"decision":s["decision"],
        "reference":s["reference"],"referenceStatus":s["referenceStatus"],"standard":s["standard"],"clips":clips});
    // The delivery manifest references the copied evidence, not another
    // project or the kept version's folder.
    for (i,w) in out.pointer_mut("/reference/worse").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        w["overlay"]=files.get(&format!("comparisonOverlay{i}")).map(|v|v["file"].clone()).unwrap_or(Value::Null);
    }
    if let Some(file)=files.get("standard") { out["standard"]["contactSheet"]=file["file"].clone(); }
    for (i,strip) in out.pointer_mut("/standard/strips").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        strip["file"]=files.get(&format!("standardClip{i}")).map(|v|v["file"].clone()).unwrap_or(Value::Null);
    }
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
            ("artifactStatus", "Saved export state: ready, pending, interrupted, error, damaged or incompatible."),
            ("artifactReady", "Valid immutable export with matching recorded file hashes."),
            ("finished", "Artifact ready and not explicitly rejected; not a statement of visual quality."),
            ("referenceStatus", "Whether explicit comparison evidence exists for the saved reference lock."),
            ("reviewProblem", "Saved comparison evidence no longer matches the immutable file or engine; the artifact itself may still be ready."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
