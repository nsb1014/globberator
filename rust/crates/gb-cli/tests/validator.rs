//! Exercise discovery through the shipped command, including Cargo's actual
//! binary (which can be in an external CARGO_TARGET_DIR) and an installed copy.
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn validated(exe: &Path, project: &Path, tools: Option<&Path>, out: &str) -> Value {
    let mut cmd = Command::new(exe);
    cmd.current_dir(project).env_remove("GLOBBERATOR_TOOLS")
        .args(["build", "recipe.json", "--lods", "600,300", "--texture", "64", "--out", out]);
    if let Some(dir) = tools { cmd.env("GLOBBERATOR_TOOLS", dir); }
    let result = cmd.output().unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let summary: Value = serde_json::from_slice(&result.stdout).unwrap();
    let report: Value = serde_json::from_slice(&fs::read(project.join(summary["report"].as_str().unwrap())).unwrap()).unwrap();
    report["validation"].clone()
}

#[test]
fn cargo_artifact_and_installed_copy_use_their_own_validator_configuration() {
    let base = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let project = base.path();
    let exe = Path::new(env!("CARGO_BIN_EXE_globberator"));
    let recipe = gb_tools::ops::new_recipe("Control", "blank").unwrap();
    fs::write(project.join("recipe.json"), recipe.to_string()).unwrap();
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools");
    let has_validator = tools.join("node_modules/gltf-validator").is_dir();
    let original = validated(exe, project, None, "original");
    if has_validator {
        assert!(original["validator"].as_str().unwrap().starts_with("Khronos glTF Validator "), "{original}");
    }
    assert_eq!(original["errors"], 0, "{original}");

    let installed = project.join("installed").join(exe.file_name().unwrap());
    fs::create_dir(installed.parent().unwrap()).unwrap();
    fs::copy(exe, &installed).unwrap();
    let relocated = validated(&installed, project, None, "installed-out");
    assert_eq!(relocated["validator"],
        "structural only (Khronos validator unavailable: run npm ci --prefix rust/tools in a Globberator checkout, then set GLOBBERATOR_TOOLS to that rust/tools folder)",
        "{relocated}");
    if has_validator {
        assert_eq!(validated(&installed, project, Some(&tools), "configured"), original);
    }
    let invalid = validated(exe, project, Some(Path::new("missing tools")), "invalid");
    let why = invalid["validator"].as_str().unwrap();
    assert!(why.contains("structural only") && why.contains("GLOBBERATOR_TOOLS") && why.contains("not a directory"), "{why}");
    assert_eq!((invalid["errors"].as_u64(), invalid["warnings"].as_u64()), (Some(0), Some(0)));
}
