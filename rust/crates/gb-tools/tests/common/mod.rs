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

/// World bind position of every skinned joint, by node name, from the GLB's
/// inverse bind matrices (float32, column-major) without the engine's loader.
pub fn glb_bind_positions(path: &Path) -> std::collections::BTreeMap<String, [f64; 3]> {
    let b = std::fs::read(path).unwrap();
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let j: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let off = 20 + n;
    let bin = &b[off + 8..off + 8 + u32::from_le_bytes(b[off..off + 4].try_into().unwrap()) as usize];
    let skin = &j["skins"][0];
    let acc = &j["accessors"][skin["inverseBindMatrices"].as_u64().unwrap() as usize];
    let view = &j["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let mut out = std::collections::BTreeMap::new();
    for (i, node) in skin["joints"].as_array().unwrap().iter().enumerate() {
        let f: Vec<f64> = (0..16).map(|k| {
            let o = start + 64 * i + 4 * k;
            f32::from_le_bytes(bin[o..o + 4].try_into().unwrap()) as f64
        }).collect();
        // Column-major: m[row][col] = f[col * 4 + row]. World = inverse(IBM).
        let m = |r: usize, c: usize| f[c * 4 + r];
        let a = [[m(0, 0), m(0, 1), m(0, 2)], [m(1, 0), m(1, 1), m(1, 2)], [m(2, 0), m(2, 1), m(2, 2)]];
        let t = [m(0, 3), m(1, 3), m(2, 3)];
        let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
        let inv = [
            [(a[1][1] * a[2][2] - a[1][2] * a[2][1]) / det, (a[0][2] * a[2][1] - a[0][1] * a[2][2]) / det, (a[0][1] * a[1][2] - a[0][2] * a[1][1]) / det],
            [(a[1][2] * a[2][0] - a[1][0] * a[2][2]) / det, (a[0][0] * a[2][2] - a[0][2] * a[2][0]) / det, (a[0][2] * a[1][0] - a[0][0] * a[1][2]) / det],
            [(a[1][0] * a[2][1] - a[1][1] * a[2][0]) / det, (a[0][1] * a[2][0] - a[0][0] * a[2][1]) / det, (a[0][0] * a[1][1] - a[0][1] * a[1][0]) / det],
        ];
        let p = [0, 1, 2].map(|r| -(inv[r][0] * t[0] + inv[r][1] * t[1] + inv[r][2] * t[2]));
        let name = j["nodes"][node.as_u64().unwrap() as usize]["name"].as_str().unwrap().to_string();
        out.insert(name, p);
    }
    out
}

/// Resolver world rest positions by bone. `rig resolve` reports `rest`
/// relative to the root, so the root's own world position is added.
pub fn resolver_rest(recipe: &Path) -> std::collections::BTreeMap<String, [f64; 3]> {
    let g = cli(&["rig", "resolve", recipe.to_str().unwrap()]).unwrap();
    let bones = g["bones"].as_array().unwrap();
    let root = bones.iter().find(|b| b["parent"].is_null()).unwrap();
    let r: Vec<f64> = root["rest"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    assert_eq!(r, [0.0, 0.0, 0.0], "the scene root sits at the world origin");
    bones.iter().map(|b| {
        let p: Vec<f64> = b["rest"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        (b["bone"].as_str().unwrap().to_string(), [p[0], p[1], p[2]])
    }).collect()
}

/// The parent joint name of every skinned joint, from the GLB node tree
/// (None for a joint whose parent is not a node).
pub fn glb_parents(path: &Path) -> std::collections::BTreeMap<String, Option<String>> {
    let j = glb_json(path);
    let nodes = j["nodes"].as_array().unwrap();
    let mut parent = vec![None; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() { parent[c.as_u64().unwrap() as usize] = Some(i); }
    }
    j["skins"][0]["joints"].as_array().unwrap().iter().map(|k| {
        let k = k.as_u64().unwrap() as usize;
        (nodes[k]["name"].as_str().unwrap().to_string(),
         parent[k].map(|p| nodes[p]["name"].as_str().unwrap_or("").to_string()))
    }).collect()
}
