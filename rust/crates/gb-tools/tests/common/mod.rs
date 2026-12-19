//! Shared helpers for tests that drive the command handler the CLI and MCP
//! both use, and read exported GLBs without the engine's own loader.
#![allow(dead_code)]
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Run one command through `gb_tools::cmd::dispatch`, as the CLI does.
pub fn cli(args: &[&str]) -> anyhow::Result<Value> {
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    gb_tools::cmd::dispatch(&argv)
}

/// A fresh, empty directory for one test.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// `GB_BLESS_FIXTURES=1` rewrites pinned fixtures from the current engine.
pub fn blessing() -> bool {
    std::env::var_os("GB_BLESS_FIXTURES").is_some()
}

pub fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn write_json(path: &Path, v: &Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, gb_tools::jsfmt::pretty(v) + "\n").unwrap();
}

/// The JSON chunk of a binary glTF file, parsed from the container bytes.
pub fn glb_json(path: &Path) -> Value {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&b[0..4], b"glTF", "{} is not a GLB", path.display());
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    assert_eq!(&b[16..20], b"JSON");
    serde_json::from_slice(&b[20..20 + n]).unwrap()
}

/// Animation names in an exported GLB, in file order.
pub fn glb_animations(path: &Path) -> Vec<String> {
    glb_json(path)["animations"]
        .as_array()
        .map(|a| a.iter().map(|x| x["name"].as_str().unwrap_or("").to_string()).collect())
        .unwrap_or_default()
}

pub fn glb_skins(path: &Path) -> usize {
    glb_json(path)["skins"].as_array().map_or(0, Vec::len)
}

/// Build a recipe file through the command handler with coarse clay and one
/// game LOD, and return the GLB path.
pub fn build(recipe: &Path, out: &Path) -> PathBuf {
    let r = cli(&[
        "build", recipe.to_str().unwrap(), "--out", out.to_str().unwrap(),
        "--voxel", "0.016", "--lods", "3000",
    ])
    .unwrap_or_else(|e| panic!("build {}: {e:#}", recipe.display()));
    assert_eq!(r["validation"]["errors"], 0, "{r}");
    PathBuf::from(r["glb"].as_str().unwrap())
}

/// SHA-256 of a file, for proving an operation left its source untouched.
pub fn digest(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).unwrap();
    Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect()
}
