//! GLB validation: a structural check in Rust, plus the Khronos validator
//! when Node and tools/node_modules are available.
use gb_gltf::Glb;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Structural checks every GLB we write must pass.
pub fn structural(bytes: &[u8]) -> Vec<String> {
    let mut issues = vec![];
    let glb = match Glb::parse(bytes) { Ok(g) => g, Err(e) => return vec![e.to_string()] };
    let acc = glb.json["accessors"].as_array().map(|a| a.len()).unwrap_or(0);
    for i in 0..acc {
        match glb.read(i) {
            Ok((values, components)) => {
                if let Some(k) = values.iter().position(|v| !v.is_finite()) {
                    issues.push(format!("accessor {i}: nonfinite value at element {}, component {}", k / components, k % components));
                }
            }
            Err(e) => issues.push(format!("accessor {i}: {e}")),
        }
    }
    for (mi, m) in glb.json["meshes"].as_array().into_iter().flatten().enumerate() {
        for p in m["primitives"].as_array().into_iter().flatten() {
            let n = p["attributes"]["POSITION"].as_u64().map(|a| glb.json["accessors"][a as usize]["count"].as_u64().unwrap_or(0)).unwrap_or(0);
            if let Some(ia) = p["indices"].as_u64() {
                if let Ok((idx, _)) = glb.read(ia as usize) {
                    if idx.iter().any(|&i| i as u64 >= n) { issues.push(format!("mesh {mi}: index out of range")); }
                    if idx.len() % 3 != 0 { issues.push(format!("mesh {mi}: index count not a multiple of 3")); }
                }
            }
            if let Some(wa) = p["attributes"]["WEIGHTS_0"].as_u64() {
                if let Ok((w, _)) = glb.read(wa as usize) {
                    if let Some(k) = w.iter().position(|v| *v < 0.0) {
                        issues.push(format!("mesh {mi}: negative skin weight at vertex {}, influence {}", k / 4, k % 4));
                    }
                    if w.chunks(4).any(|c| (c.iter().sum::<f64>() - 1.0).abs() > 2e-3) { issues.push(format!("mesh {mi}: weights not normalised")); }
                }
            }
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_gltf::{Document, Joint, Material, MeshData};

    fn triangle() -> Document {
        Document {
            scene_name: "validator fixture".into(),
            joints: vec![Joint { name: "root".into(), parent: None, rest: [0.0; 3] }],
            meshes: vec![MeshData {
                name: "Triangle".into(),
                positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.],
                normals: [0., 0., 1.].repeat(3),
                joints: vec![0; 12],
                weights: [1., 0., 0., 0.].repeat(3),
                indices: vec![0, 1, 2],
                ..Default::default()
            }],
            material: Material::Clay { name: "Clay".into(), roughness: 0.85 },
            animations: vec![],
            scene_extras: None,
        }
    }

    #[test]
    fn recognize_the_executable_layout_and_workspace_identity() {
        use std::fs;
        let scratch = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let repo = scratch.path();
        let rust = repo.join("rust");
        let tools = rust.join("tools");
        let deps = tools.join("node_modules/gltf-validator");
        fs::create_dir_all(&deps).unwrap();
        for file in [tools.join("validate.mjs"), deps.join("package.json")] { fs::write(file, "").unwrap(); }
        let source = repo.join("unused-checkout");
        let out = repo.join("external-target/release/build/gb-tools-id/out");
        let locate = |exe: &Path| locate_tools(None, Some(exe), &out, &source);
        let target = rust.join("target/release/globberator");
        assert!(locate(&target).is_err());
        for f in ["crates/gb-cli/src/main.rs", "crates/gb-tools/src/validate.rs"] {
            let src = rust.join(f);
            fs::create_dir_all(src.parent().unwrap()).unwrap();
            fs::write(src, "").unwrap();
        }
        fs::write(rust.join("Cargo.toml"), "[workspace]").unwrap();
        assert!(locate(&target).is_err());
        fs::write(rust.join("Cargo.toml"), include_str!("../../../Cargo.toml")).unwrap();
        for exe in [target, rust.join("target/a-target/debug/deps/test"), rust.join("globberator"), repo.join("globberator")] {
            assert_eq!(locate(&exe).unwrap(), tools);
        }
        assert!(locate(&rust.join("unrelated/nested/bin/globberator")).is_err());
        let external = repo.join("external-target/release");
        for unit_out in [out.clone(), external.join("build/gb-tools/0123456789abcdef/out")] {
            for executable in [external.join("globberator"), external.join("deps/test"),
                external.join("build/gb-tools/9876543210abcdef/out/test")] {
                assert_eq!(locate_tools(None, Some(&executable), &unit_out, &rust).unwrap(), tools);
            }
            assert!(locate_tools(None, Some(&external.join("installed/globberator")), &unit_out, &rust).is_err());
        }
        let configured = |dir: &Path| locate_tools(Some(dir.as_os_str()), Some(&rust.join("globberator")), &out, &source);
        assert_eq!(configured(&tools).unwrap(), tools);
        assert!(configured(Path::new("")).unwrap_err().contains("empty"));
        assert!(configured(&rust).unwrap_err().contains("missing validate.mjs"));
        fs::remove_file(deps.join("package.json")).unwrap();
        assert!(configured(&tools).unwrap_err().contains("missing installed gltf-validator"));
    }

    #[test]
    fn rejects_nonfinite_components_and_negative_normalised_weights() {
        let mut doc = triangle();
        assert!(structural(&doc.to_glb().unwrap()).is_empty());
        doc.meshes[0].normals[5] = f32::NAN;
        doc.meshes[0].weights[4..8].copy_from_slice(&[-0.25, 1.25, 0., 0.]);
        let issues = structural(&doc.to_glb().unwrap());
        assert!(issues.iter().any(|e| e.contains("nonfinite value at element 1, component 2")), "{issues:?}");
        assert!(issues.iter().any(|e| e.contains("negative skin weight at vertex 1, influence 0")), "{issues:?}");
        assert!(!issues.iter().any(|e| e.contains("not normalised")), "{issues:?}");
    }
}

const UNAVAILABLE: &str = "run npm ci --prefix rust/tools in a Globberator checkout, then set GLOBBERATOR_TOOLS to that rust/tools folder";

/// Recognize this Rust workspace, not merely a directory named "tools".
/// The checkout (like an explicitly configured tools directory) must itself be trusted.
fn checkout(root: &Path) -> bool {
    use std::io::Read;
    if !root.join("crates/gb-cli/src/main.rs").is_file() || !root.join("crates/gb-tools/src/validate.rs").is_file() {
        return false;
    }
    let manifest = root.join("Cargo.toml");
    if !manifest.is_file() { return false; }
    let mut text = String::new();
    std::fs::File::open(manifest).and_then(|file| file.take(8192).read_to_string(&mut text)).is_ok()
        && text.lines().any(|l| l.trim() == r#"repository = "https://github.com/nsb1014/globberator""#)
        && text.lines().any(|l| l.trim() == "[workspace]")
}

fn installed(dir: &Path) -> Result<(), &'static str> {
    if !dir.is_dir() { Err("not a directory") }
    else if !dir.join("validate.mjs").is_file() { Err("missing validate.mjs") }
    else if !dir.join("node_modules/gltf-validator/package.json").is_file() { Err("missing installed gltf-validator") }
    else { Ok(()) }
}

/// Cargo outputs can live in profile/, profile/deps/, or the per-unit
/// profile/build/<crate>/<hash>/out/ layout. No filesystem search is involved.
fn cargo_profile(dir: &Path) -> Option<&Path> {
    if dir.ends_with("deps") { return dir.parent(); }
    if dir.ends_with("out") {
        let unit = dir.parent()?;
        let package = unit.parent()?;
        let build = if package.ends_with("build") { package } else {
            let hash = unit.file_name()?.to_str()?;
            if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
            package.parent()?.ends_with("build").then_some(package.parent()?)?
        };
        return build.parent();
    }
    Some(dir)
}

/// A local build may use a separate CARGO_TARGET_DIR and/or target triple.
/// Never probe the saved source path for a copy installed outside that build location.
fn locate_tools(configured: Option<&std::ffi::OsStr>, exe: Option<&Path>, out_dir: &Path, source: &Path) -> Result<PathBuf, String> {
    if let Some(value) = configured {
        if value.is_empty() { return Err("GLOBBERATOR_TOOLS is empty".into()); }
        let dir = std::path::absolute(Path::new(value)).map_err(|e| format!("GLOBBERATOR_TOOLS: {e}"))?;
        installed(&dir).map_err(|why| format!("GLOBBERATOR_TOOLS {}: {why}", dir.display()))?;
        return Ok(dir);
    }
    let dir = exe.and_then(Path::parent).ok_or(UNAVAILABLE)?;
    let profile = cargo_profile(dir).unwrap_or(dir);
    if Some(profile) == cargo_profile(out_dir) && checkout(source) {
        let tools = source.join("tools");
        if installed(&tools).is_ok() { return Ok(tools); }
    }
    // Only the checkout root, its rust/ directory, or its conventional Cargo
    // output layout. Do not search the launch directory or walk arbitrary parents.
    let target = if profile.ends_with("release") || profile.ends_with("debug") {
        profile.parent().and_then(|p| if p.ends_with("target") { Some(p) } else { p.parent().filter(|p| p.ends_with("target")) })
    } else { None };
    for root in [Some(dir.join("rust")), Some(dir.to_owned()), target.and_then(Path::parent).map(Path::to_owned)].into_iter().flatten() {
        let tools = root.join("tools");
        if checkout(&root) && installed(&tools).is_ok() { return Ok(tools); }
    }
    Err(UNAVAILABLE.into())
}

fn tools_dir() -> Result<PathBuf, String> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("gb-tools crate under rust/crates");
    let configured = std::env::var_os("GLOBBERATOR_TOOLS");
    // MCP can switch cwd to an asset project. Only the server launcher,
    // not a project-relative path, may select the executable validator.
    if gb_core::file_access::scoped() && configured.as_deref().is_some_and(|v| !v.is_empty() && !Path::new(v).is_absolute()) {
        return Err("GLOBBERATOR_TOOLS must be an absolute trusted tools directory for MCP".into());
    }
    locate_tools(configured.as_deref(), std::env::current_exe().ok().as_deref(), Path::new(env!("OUT_DIR")), source)
}

/// Khronos validator on a written file (None when unavailable).
pub fn khronos(path: &Path) -> Option<Value> {
    run_khronos(&tools_dir().ok()?, path)
}

fn run_khronos(dir: &Path, path: &Path) -> Option<Value> {
    gb_core::file_access::path(path, false).ok()?;
    let out = std::process::Command::new("node").arg(dir.join("validate.mjs")).arg(path).output().ok()?;
    if !out.status.success() { return Some(json!({"validator": "Khronos validator failed", "errors": 1, "warnings": 0, "messages": [String::from_utf8_lossy(&out.stderr).to_string()]})); }
    serde_json::from_slice(&out.stdout).ok()
}

/// Validate bytes: structural always, Khronos if available.
pub fn validate_bytes(bytes: &[u8], name: &str) -> Value {
    let issues = structural(bytes);
    // No scratch export is needed when only structural validation runs.
    let tools = tools_dir();
    let kh = tools.as_ref().ok().and_then(|tools| {
        let scratch = gb_core::file_access::ScratchDir::new(&gb_core::file_access::temp_dir()).ok()?;
        let tmp = scratch.path().join(name);
        gb_core::file_access::create_new(&tmp).ok().and_then(|mut f| {
            use std::io::Write;
            f.write_all(bytes).ok()
        })?;
        run_khronos(tools, &tmp)
    });
    match kh {
        Some(mut v) => {
            if !issues.is_empty() {
                v["errors"] = json!(v["errors"].as_u64().unwrap_or(0) + issues.len() as u64);
                let msgs = v["messages"].as_array_mut().unwrap();
                for i in issues { msgs.push(json!(format!("error STRUCTURE: {i}"))); }
            }
            v
        }
        None => json!({"validator": format!("structural only (Khronos validator unavailable: {})", tools.as_ref().err().map(String::as_str).unwrap_or("could not run Node validation")), "errors": issues.len(), "warnings": 0, "infos": 0, "messages": issues}),
    }
}
