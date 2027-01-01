//! Optional Agent Skills from the same files as the standalone plugin.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, io::Read, path::{Path, PathBuf}};

const NAMES: [&str; 5] = [
    "globberator-shape", "globberator-rig", "globberator-animate",
    "globberator-match-reference", "globberator-review-fix",
];
const MAX_SKILL_BYTES: u64 = 8192;

fn source_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Released packages keep the plugin next to the executable. A developer
/// binary can also read the canonical files in its build-time source tree.
fn installation_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("plugins/globberator/skills").exists() || dir.join("viewer.html").is_file() {
                return dir.to_path_buf();
            }
        }
    }
    source_root()
}

/// Installed documentation is a bounded runtime resource, never a project
/// path supplied by a request. Only the five known entries may be opened.
fn read_skill(base: &Path, name: &str) -> Result<(Value, String)> {
    ensure!(NAMES.contains(&name), "unknown skill {name:?}; available names: {}", NAMES.join(", "));
    let base = base.canonicalize().context("optional skill installation folder is missing")?;
    let mut path = base.clone();
    for part in ["plugins", "globberator", "skills", name, "SKILL.md"] {
        path.push(part);
        let meta = fs::symlink_metadata(&path).with_context(|| format!("missing optional skill file or folder {}", path.display()))?;
        ensure!(!meta.file_type().is_symlink(), "refusing linked skill resource {}", path.display());
        ensure!(path.canonicalize()? == path, "refusing redirected skill resource {}", path.display());
        if part == "SKILL.md" {
            ensure!(meta.is_file() && meta.len() <= MAX_SKILL_BYTES, "invalid or oversized skill file {}", path.display());
        } else {
            ensure!(meta.is_dir(), "expected skill folder {}", path.display());
        }
    }
    let mut text = String::new();
    fs::File::open(&path)?.take(MAX_SKILL_BYTES + 1).read_to_string(&mut text)?;
    ensure!(text.len() as u64 <= MAX_SKILL_BYTES, "oversized skill file {}", path.display());
    // Canonical files use a small, plain YAML header, with single-line
    // name and description. Do not load or interpret arbitrary YAML.
    let mut lines = text.lines();
    ensure!(lines.next() == Some("---"), "invalid skill header {}", path.display());
    let actual = lines.next().and_then(|line| line.strip_prefix("name: "));
    ensure!(actual == Some(name), "skill name must match its folder {}", path.display());
    let description = lines.next().and_then(|line| line.strip_prefix("description: "))
        .filter(|s| !s.trim().is_empty() && s.chars().count() <= 1024)
        .context("invalid skill description")?;
    ensure!(lines.next() == Some("---"), "invalid skill header {}", path.display());
    let meta = json!({"name":name, "description":description, "path":path.display().to_string()});
    Ok((meta, text))
}

fn from_root(base: &Path, name: Option<&str>) -> Result<Value> {
    if let Some(name) = name {
        if !NAMES.contains(&name) { bail!("unknown skill {name:?}; available names: {}", NAMES.join(", ")); }
        let (mut meta, text) = read_skill(base, name)?;
        meta["content"] = json!(text);
        return Ok(json!({"skill":meta}));
    }
    let mut list = Vec::new();
    let mut unavailable = Vec::new();
    for name in NAMES {
        match read_skill(base, name) {
            Ok((meta, _)) => list.push(meta), // Only metadata, not all five bodies.
            Err(e) => unavailable.push(json!({"name":name,"reason":format!("{e:#}")})),
        }
    }
    let mut result = json!({"skills":list});
    if !unavailable.is_empty() { result["unavailable"] = json!(unavailable); }
    Ok(result)
}

pub(crate) fn lookup(name: Option<&str>) -> Result<Value> {
    from_root(&installation_root(), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_is_exact_and_uses_the_canonical_files() {
        let root = source_root();
        let list = from_root(&root, None).unwrap();
        let entries = list["skills"].as_array().unwrap();
        assert_eq!(entries.len(), NAMES.len(), "{list}");
        for (entry, name) in entries.iter().zip(NAMES) {
            assert_eq!(entry["name"], name);
            assert!(entry["description"].as_str().is_some_and(|s| !s.is_empty()));
            assert!(entry.get("content").is_none(), "{entry}");
            let one = from_root(&root, Some(name)).unwrap();
            assert_eq!(one["skill"]["description"], entry["description"]);
            assert_eq!(one["skill"]["path"], entry["path"]);
            let file = fs::read_to_string(root.join("plugins/globberator/skills").join(name).join("SKILL.md")).unwrap();
            assert_eq!(one["skill"]["content"], file);
        }
        assert!(from_root(&root, Some("../LICENSE")).is_err());
        assert!(from_root(&root, Some("shape")).is_err());
        let empty = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let missing = from_root(empty.path(), None).unwrap();
        assert!(missing["skills"].as_array().unwrap().is_empty());
        assert_eq!(missing["unavailable"].as_array().unwrap().len(), NAMES.len());
    }
}
