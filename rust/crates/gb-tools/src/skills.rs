//! Optional Agent Skills from the same files as the standalone plugin.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, io::{BufRead, BufReader, Read}, path::{Path, PathBuf}};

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
fn read_skill(base: &Path, name: &str, include_body: bool) -> Result<Value> {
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
    // Canonical files use a small, plain YAML header, with single-line
    // name and description. Metadata discovery and MCP startup parse only
    // those four lines; only an exact selected name reads the body.
    let mut reader = BufReader::with_capacity(128, fs::File::open(&path)?.take(MAX_SKILL_BYTES + 1));
    let mut text = String::new();
    for _ in 0..4 {
        ensure!(reader.read_line(&mut text)? > 0, "incomplete skill header {}", path.display());
    }
    ensure!(text.len() as u64 <= MAX_SKILL_BYTES, "oversized skill header {}", path.display());
    let mut lines = text.lines();
    ensure!(lines.next() == Some("---"), "invalid skill header {}", path.display());
    let actual = lines.next().and_then(|line| line.strip_prefix("name: "));
    ensure!(actual == Some(name), "skill name must match its folder {}", path.display());
    let description = lines.next().and_then(|line| line.strip_prefix("description: "))
        .filter(|s| !s.trim().is_empty() && s.chars().count() <= 1024)
        .context("invalid skill description")?;
    ensure!(lines.next() == Some("---"), "invalid skill header {}", path.display());
    let mut meta = json!({"name":name, "description":description, "path":path.display().to_string()});
    if include_body {
        reader.read_to_string(&mut text)?;
        ensure!(text.len() as u64 <= MAX_SKILL_BYTES, "oversized skill file {}", path.display());
        meta["content"] = json!(text);
    }
    Ok(meta)
}

fn from_root(base: &Path, name: Option<&str>) -> Result<Value> {
    if let Some(name) = name {
        if !NAMES.contains(&name) { bail!("unknown skill {name:?}; available names: {}", NAMES.join(", ")); }
        return Ok(json!({"skill":read_skill(base, name, true)?}));
    }
    let mut list = Vec::new();
    let mut unavailable = Vec::new();
    for name in NAMES {
        match read_skill(base, name, false) {
            Ok(meta) => list.push(meta),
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

/// Always-visible MCP discovery, from the same canonical headers as
/// the optional skills tool. Missing optional files do not stop startup.
fn descriptions_from(base: &Path) -> String {
    NAMES.iter().filter_map(|name| {
        let meta = read_skill(base, name, false).ok()?;
        Some(format!("{}: {}", meta["name"].as_str()?, meta["description"].as_str()?))
    }).collect::<Vec<_>>().join("\n")
}

pub fn mcp_descriptions() -> String {
    descriptions_from(&installation_root())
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
        let descriptions = descriptions_from(&root);
        let expected = entries.iter().map(|s| format!("{}: {}", s["name"].as_str().unwrap(), s["description"].as_str().unwrap())).collect::<Vec<_>>().join("\n");
        assert_eq!(descriptions, expected);
        assert_eq!(descriptions.lines().count(), NAMES.len());
        assert!(descriptions.chars().count() <= 800, "{descriptions}");
        assert!(from_root(&root, Some("../LICENSE")).is_err());
        assert!(from_root(&root, Some("shape")).is_err());
        let empty = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let missing = from_root(empty.path(), None).unwrap();
        assert!(missing["skills"].as_array().unwrap().is_empty());
        assert_eq!(missing["unavailable"].as_array().unwrap().len(), NAMES.len());
        assert!(descriptions_from(empty.path()).is_empty());
    }

    /// The examples available to an author must name actual commands,
    /// options and technical lookup paths. The field registry validates
    /// its JSON examples; the short clip and historical walk fixture are built below.
    #[test]
    fn published_skill_command_examples_resolve() {
        for name in NAMES {
            let skill = read_skill(&source_root(), name, true).unwrap();
            let text = skill["content"].as_str().unwrap();
            let mut count = 0;
            for quoted in text.split('`').skip(1).step_by(2) {
                let Some(command) = quoted.strip_prefix("globberator ") else { continue };
                let argv: Vec<String> = command.split_whitespace().map(String::from).collect();
                assert!(crate::actions::commands().contains(&argv[0].as_str()), "{name}: {command}");
                crate::actions::known(&argv).unwrap_or_else(|e| panic!("{name}: {command}: {e}"));
                crate::actions::accept(&argv).unwrap_or_else(|e| panic!("{name}: {command}: {e}"));
                if argv[0] == "help" {
                    let words: Vec<_> = argv.iter().skip(1).map(String::as_str).collect();
                    crate::actions::help(&words).unwrap_or_else(|e| panic!("{name}: {command}: {e}"));
                } else if argv[0] == "describe" && argv.get(1).is_some_and(|a| a == "--field") {
                    assert!(crate::fields::known(&argv[2]).unwrap(), "{name}: {command}");
                }
                count += 1;
            }
            assert!(count > 0, "{name}: no command examples");
        }
    }

    /// Preserve the previously validated grounded walk as an internal fixture.
    #[test]
    fn grounded_walk_fixture_verifies_all_plants_and_holds() {
        let clip = include_str!("../tests/fixtures/skill_grounded_walk.json");
        let mut rig: Value = serde_json::from_str(include_str!("../tests/fixtures/hold_loop_four_planted.json")).unwrap();
        rig["motion"]["clips"]["walk"] = serde_json::from_str(clip).unwrap();
        rig["motion"]["include"] = json!(["walk"]);
        let built = crate::pipeline::build_asset(
            &gb_core::Recipe::from_value(rig).unwrap(),
            &crate::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() },
        ).unwrap();
        let row = built.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "walk").unwrap();
        assert_eq!(row["grounded"], true, "{row}");
        let plants: Vec<_> = row["typedContacts"].as_array().unwrap().iter().filter(|c| c["type"] == "plant").collect();
        let holds = row["holds"].as_array().unwrap();
        assert_eq!(plants.len(), 4, "{plants:?}");
        assert_eq!(holds.len(), 4, "{holds:?}");
        for limb in ["hind_L", "fore_L", "hind_R", "fore_R"] {
            let plant = plants.iter().find(|p| p["limb"] == limb).unwrap_or_else(|| panic!("missing plant {limb}: {plants:?}"));
            assert_eq!(plant["op"], format!("{limb}_down"));
            assert_eq!(plant["verified"], true, "{plant}");
            assert!(plant["frames"].as_u64().is_some_and(|n| n > 0), "{plant}");
            let hold = holds.iter().find(|h| h["id"] == limb).unwrap_or_else(|| panic!("missing hold {limb}: {holds:?}"));
            assert_eq!(hold["reached"], true, "{hold}");
        }
    }

    /// Build the literal short clip exposed in the skill. No inferred gait.
    #[test]
    fn published_skill_clip_has_one_of_each_construct_and_builds() {
        let skill = include_str!("../../../../plugins/globberator/skills/globberator-animate/SKILL.md").replace("\r\n", "\n");
        let (_, after) = skill.split_once("```json\n").expect("clip JSON");
        let (clip, _) = after.split_once("\n```").expect("end clip JSON");
        let clip: Value = serde_json::from_str(clip).unwrap();
        assert_eq!(clip["tracks"].as_object().unwrap().len(), 1);
        assert_eq!(clip["rootMotion"].as_array().unwrap().len(), 2);
        let ops = clip["ops"].as_array().unwrap();
        assert_eq!(ops.len(), 3);
        assert_eq!(ops[0]["op"], "hold");
        assert_eq!(ops[0]["at"].as_array().unwrap().len(), 2);
        assert_eq!(ops[1]["op"], "plant");
        assert_eq!(ops[2]["op"], "release");
        let mut rig: Value = serde_json::from_str(include_str!("../tests/fixtures/hold_loop_four_planted.json")).unwrap();
        rig["motion"]["clips"]["syntax"] = clip;
        rig["motion"]["include"] = json!(["syntax"]);
        let built = crate::pipeline::build_asset(
            &gb_core::Recipe::from_value(rig).unwrap(),
            &crate::BuildOptions { texture: 64, ao_rays: 4, ..Default::default() },
        ).unwrap();
        assert_eq!(built.report["validation"]["errors"], 0);
        let row = built.report["clips"].as_array().unwrap().iter().find(|c| c["name"] == "syntax").unwrap();
        assert_eq!(row["holds"].as_array().unwrap().len(), 1, "{row}");
        let contacts = row["typedContacts"].as_array().unwrap();
        assert!(contacts.iter().any(|c| c["type"] == "plant"), "{row}");
    }

    #[test]
    fn metadata_does_not_decode_the_skill_body() {
        let root = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let folder = root.path().join("plugins/globberator/skills/globberator-shape");
        fs::create_dir_all(&folder).unwrap();
        // Deliberately invalid UTF-8 in a synthetic body: the four valid
        // header lines remain readable, but requesting this body fails.
        let mut file = b"---\nname: globberator-shape\ndescription: Use when shaping.\n---\n".to_vec();
        file.push(0xff);
        fs::write(folder.join("SKILL.md"), file).unwrap();
        let meta = read_skill(root.path(), "globberator-shape", false).unwrap();
        assert_eq!(meta["description"], "Use when shaping.");
        assert!(meta.get("content").is_none());
        assert_eq!(descriptions_from(root.path()), "globberator-shape: Use when shaping.");
        assert!(read_skill(root.path(), "globberator-shape", true).is_err());
    }
}
