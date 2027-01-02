//! Local standards are snapshots of explicitly approved deliveries. A kept version
//! pins the one it may explicitly be compared with.
use crate::render::{render_one, RenderArgs, Source};
use anyhow::{ensure, Context, Result};
use gb_render::contact_sheet;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
};

pub fn folder(project: Option<&str>) -> Result<PathBuf> {
    let root = project
        .map(PathBuf::from)
        .or_else(gb_core::file_access::project)
        .or_else(|| std::env::var_os("GLOBBERATOR_PROJECT").map(PathBuf::from))
        .unwrap_or(std::env::current_dir()?);
    let dir = root.join(".globberator");
    gb_core::file_access::create_dir_all(&dir)?;
    // Keep outputs private in downstream projects too. Never replace a user's rules.
    match gb_core::file_access::write_new(dir.join(".gitignore"), b"*\n") {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    for sub in ["references", "presets"] {
        gb_core::file_access::create_dir_all(dir.join(sub))?;
    }
    Ok(gb_core::file_access::canonicalize(&dir)?)
}

fn read(path: &Path) -> Result<Value> {
    serde_json::from_slice(&gb_core::file_access::read_data(path).with_context(|| path.display().to_string())?)
        .with_context(|| path.display().to_string())
}

pub fn check_name(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty()
            && !id.starts_with('.')
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)),
        gb_core::diagnostic::Diagnostic::error("project.invalidName",id,"--id","invalid project reference name",Some(json!(id)),json!({"type":"string","pattern":"^[A-Za-z0-9_-][A-Za-z0-9_.-]*$"}))
    );
    Ok(())
}

pub fn selected(root: &Path, requested: Option<&str>) -> Result<Option<PathBuf>> {
    let id = match requested {
        Some(n) => n.to_string(),
        None => match gb_core::file_access::read_to_string(root.join("active")) {
            Ok(s) => s.trim().to_string(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        },
    };
    if id == "none" {
        return Ok(None);
    }
    check_name(&id)?;
    let dir = root.join("references").join(&id);
    ensure!(
        gb_core::file_access::is_file(dir.join("standard.json")) && gb_core::file_access::is_file(dir.join("asset.glb")),
        gb_core::diagnostic::Diagnostic::error("project.unknownReference",&id,"--id","unknown or incomplete project reference",Some(json!(id)),json!({"required":["standard.json","asset.glb"]}))
    );
    Ok(Some(dir))
}

pub fn list(root: &Path) -> Result<Value> {
    let mut names = vec![];
    for e in gb_core::file_access::read_dir(root.join("references"))? {
        let p = e?.path();
        if gb_core::file_access::is_file(p.join("standard.json")) {
            names.push(p);
        }
    }
    names.sort();
    match selected(root, None) {
        Ok(active) => Ok(json!({"folder":root,"references":names,"active":active})),
        Err(err) => {
            Ok(json!({"folder":root,"references":names,"active":null,"warning":err.to_string()}))
        }
    }
}

pub fn select(root: &Path, id: &str) -> Result<Value> {
    let dir = selected(root, Some(id))?;
    gb_core::file_access::write(root.join("active"), id)?;
    Ok(json!({"active":dir,"contactSheet":dir.as_ref().map(|p|p.join("sheet.png"))}))
}

/// Make a standard of a delivery, whose files must still be the ones that were saved.
pub fn promote(root: &Path, delivery: &Path, id: &str) -> Result<Value> {
    check_name(id)?;
    ensure!(id != "none", gb_core::diagnostic::Diagnostic::error("project.reservedName",id,"--id","reserved name",Some(json!(id)),json!({"not":{"const":"none"}})));
    let mut made = read(&delivery.join(crate::keep::DELIVERY)).context("--dir is the folder that kept RECIPE --deliver wrote")?;
    ensure!(made["format"] == crate::keep::DELIVERY_FORMAT, gb_core::diagnostic::Diagnostic::error("project.deliveryFormat",id,"/format","not a delivery",made.get("format").cloned(),json!({"const":crate::keep::DELIVERY_FORMAT})));
    ensure!(made["artifactReady"] == true && made["decision"]["is"]!="rejected", gb_core::diagnostic::Diagnostic::error("project.deliveryNotReady",id,"/artifactReady","delivery has no ready immutable artifact",Some(json!({"artifactReady":made["artifactReady"],"decision":made["decision"]})),json!({"artifactReady":true,"decision":{"not":{"const":"rejected"}}})));
    for kind in ["recipe", "glb", "report", "sidecar", "sheet"] { ensure!(made["files"][kind].is_object(), gb_core::diagnostic::Diagnostic::error("project.deliveryFile",id,format!("/files/{kind}"),"delivery file entry missing or invalid",made["files"].get(kind).cloned(),json!({"type":"object"}))); }
    let mut files = vec![];
    let mut video = None;
    for (kind, f) in made["files"].as_object().context("the delivery lists no files")? {
        // Legacy quality evidence is historical, not a new project standard.
        if kind=="checkReport" { continue; }
        let name = Path::new(f["file"].as_str().unwrap_or("")).file_name().context("a file of the delivery has no name")?;
        if kind == "video" {
            video = Some((name.to_owned(), f["sha256"].as_str().unwrap_or("").to_owned()));
            continue;
        }
        let limit = if kind == "glb" { gb_core::asset_io::GLB_BYTES } else { gb_core::asset_io::DATA_BYTES };
        let bytes = gb_core::asset_io::read(&delivery.join(name),limit).with_context(|| delivery.join(name).display().to_string())?;
        ensure!(f["sha256"] == format!("{:x}", Sha256::digest(&bytes)).as_str(), gb_core::diagnostic::Diagnostic::error("project.deliveryChanged",id,format!("/files/{}/sha256",gb_core::diagnostic::pointer(kind)),"delivery file changed",Some(json!(format!("{:x}",Sha256::digest(&bytes)))),json!({"const":f["sha256"]})));
        let to = match kind.as_str() { "glb" => "asset.glb".into(), "report" => "report.json".into(), "sidecar" => "asset.json".into(), _ => name.to_string_lossy().into_owned() };
        files.push((to, bytes));
    }
    let dst = root.join("references").join(id);
    gb_core::file_access::create_dir(&dst).context("choose a fresh standard name, existing references are preserved")?;
    // Publish the manifest last. Incomplete snapshots are never selected.
    made["name"] = json!(id);
    if let Some(m)=made.as_object_mut() {
        for k in ["check","pass","checks","notRun","failures"] { m.remove(k); }
    }
    if let Some(m)=made["files"].as_object_mut(){m.remove("checkReport");}
    if let Some(m)=made["reference"].as_object_mut(){m.remove("pass");}
    if made["decision"]["is"]=="overridden" { if let Some(m)=made.as_object_mut(){m.remove("decision");} }
    let result = (|| -> Result<()> {
        for (to, bytes) in &files { gb_core::file_access::write(dst.join(to), bytes)?; }
        if let Some((name, expected)) = video {
            use std::io::{Read, Write};
            let from = delivery.join(&name);
            let pending = gb_core::file_access::Output::new_file(dst.join(name))?;
            let mut input = gb_core::file_access::open(&from)?;
            let mut file = pending.create()?;
            let mut digest = Sha256::new();
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = input.read(&mut buf)?;
                if n == 0 { break; }
                digest.update(&buf[..n]);
                file.write_all(&buf[..n])?;
            }
            let actual=format!("{:x}",digest.finalize()); ensure!(expected == actual, gb_core::diagnostic::Diagnostic::error("project.deliveryChanged",id,"/files/video/sha256","delivery video changed",Some(json!(actual)),json!({"const":expected})));
            drop(file);
            pending.finish()?;
        }
        Ok(gb_core::file_access::write(dst.join("standard.json"), serde_json::to_vec_pretty(&made)?)?)
    })();
    if let Err(err) = result {
        let _ = gb_core::file_access::remove_dir_all(&dst);
        return Err(err);
    }
    select(root, id)
}

/// Sheets in `out`: the standard beside this model, at rest and in each clip both have.
/// `sha256` is the model that was chosen, which must be the one that is drawn.
pub fn compare(dir: &Path, sha256: &str, src: &Source, out: &Path, clips: &[String]) -> Result<Value> {
    let glb = dir.join("asset.glb");
    let bytes = gb_core::file_access::read(&glb).with_context(|| glb.display().to_string())?;
    ensure!(sha256 == format!("{:x}", Sha256::digest(&bytes)), gb_core::diagnostic::Diagnostic::error("project.standardChanged","standard","/sha256","project standard changed",Some(json!(format!("{:x}",Sha256::digest(&bytes)))),json!({"const":sha256})));
    let reference = Source::from_bytes(&bytes, 0)?;
    let args = RenderArgs {
        width: 480,
        height: 320,
        ..Default::default()
    };
    let mut missing = vec![];
    let mut strips = vec![];
    let reference_names = reference.clip_names();
    let current_names = src.clip_names();
    let absent: Vec<_> = reference_names
        .iter()
        .filter(|c| !current_names.contains(c))
        .collect();
    let mut pairs = vec![];
    for view in ["side", "front", "three_quarter"] {
        for (label, subject) in [("standard", &reference), ("current", src)] {
            pairs.push((
                format!("{label} {view}"),
                render_one(subject, view, None, 0., &args)?,
            ));
        }
    }
    let path = out.join("standard_comparison.png");
    contact_sheet(&pairs, 2, Some("Project standard / current"))?.save(&path)?;
    for (index, clip) in clips.iter().enumerate() {
        if !reference_names.contains(clip) || !current_names.contains(clip) {
            missing.push(clip);
            continue;
        }
        pairs.clear();
        for i in 0..=4 {
            let phase = i as f64 / 4.;
            for (label, subject) in [("standard", &reference), ("current", src)] {
                let t = subject.duration(clip)? * phase;
                pairs.push((
                    format!("{label} {phase:.2}"),
                    render_one(subject, "side", Some(clip), t, &args)?,
                ));
            }
        }
        let strip = out.join(format!("standard_clip_{index:03}.png"));
        contact_sheet(&pairs, 2, Some(clip))?.save(&strip)?;
        strips.push(json!({"clip":clip,"file":strip}));
    }
    Ok(
        json!({"reference":dir,"contactSheet":path,"strips":strips,"unmatchedClips":missing,"standardOnly":absent}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_standards_are_explicit_isolated_and_write_once() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "gb-standards-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let root = folder(dir.to_str())?;
        let other = folder(dir.join("other").to_str())?;
        assert!(root.join("presets").is_dir());
        assert_eq!(gb_core::file_access::read_to_string(root.join(".gitignore"))?, "*\n");
        assert!(selected(&root, None)?.is_none());
        let src = dir.join("delivery");
        gb_core::file_access::create_dir(&src)?;
        assert!(promote(&root, &src, "v1").is_err(), "nothing was delivered");
        let hash = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
        let made = |check: &str| json!({"format": "globberator.delivery", "artifactReady":true,"check": check, "files": {"glb": {"file": "test.glb", "sha256": hash("snapshot")},
            "recipe": {"file": "recipe.json", "sha256": hash("{}")}, "report": {"file": "test.report.json", "sha256": hash("{}")},
            "sidecar": {"file": "test.asset.json", "sha256": hash("{}")}, "sheet": {"file": "sheet.png", "sha256": hash("")}}});
        let state = |check: &str| gb_core::file_access::write(src.join("delivery.json"), made(check).to_string());
        for f in ["recipe.json", "test.report.json", "test.asset.json"] { gb_core::file_access::write(src.join(f), "{}")?; }
        gb_core::file_access::write(src.join("sheet.png"), "")?;
        state("passed")?;
        assert!(promote(&root, &src, "v1").is_err(), "the model is missing");
        assert!(!root.join("references/v1").exists());
        gb_core::file_access::write(src.join("test.glb"), "edited")?;
        assert!(promote(&root, &src, "v1").is_err(), "the model was changed");
        gb_core::file_access::write(src.join("test.glb"), "snapshot")?;
        state("failed")?;
        assert!(promote(&root, &src, "previous-failure").is_ok(), "historical quality verdicts do not affect an intact delivery");
        assert!(read(&root.join("references/previous-failure/standard.json"))?.get("check").is_none());
        state("passed")?;
        assert!(promote(&root, &src, "../bad").is_err());
        // Every part of a delivery has to be there, and it has to be one.
        gb_core::file_access::remove_file(src.join("test.report.json"))?;
        assert!(promote(&root, &src, "v1").is_err(), "the report's file is gone");
        gb_core::file_access::write(src.join("test.report.json"), "{}")?;
        for (path, code) in [("/files/report", "project.deliveryFile"), ("/format", "project.deliveryFormat")] {
            let mut bad = made("passed");
            *bad.pointer_mut(path).unwrap() = Value::Null;
            gb_core::file_access::write(src.join("delivery.json"), bad.to_string())?;
            let e=promote(&root,&src,"v1").unwrap_err();let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();assert_eq!((d.code,d.path.as_str()),(code,path));assert_eq!(d.received.as_ref(),Some(&Value::Null));assert!(!root.join("references/v1").exists());
        }
        state("passed")?;
        promote(&root, &src, "v1")?;
        let pinned = selected(&root, None)?.unwrap();
        assert!(promote(&root, &src, "v1").is_err(), "a standard is written once");
        assert_eq!(gb_core::file_access::read_to_string(pinned.join("asset.glb"))?, "snapshot");
        assert!(selected(&other, None)?.is_none());
        assert!(select(&other, "v1").is_err());
        select(&root, "none")?;
        assert!(selected(&root, None)?.is_none());
        assert_eq!(selected(&root, Some("v1"))?, Some(pinned));
        assert_eq!(list(&root)?["references"].as_array().unwrap().len(), 2);
        gb_core::file_access::remove_dir_all(dir)?;
        Ok(())
    }
}
