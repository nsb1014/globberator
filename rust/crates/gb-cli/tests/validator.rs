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

    // The standalone diagnostic returns a structured report on success and
    // on invalid files or missing explicitly required clips; its process
    // status distinguishes those outcomes, not artistic quality.
    let glb = fs::read_dir(project.join("original")).unwrap()
        .filter_map(Result::ok).map(|e|e.path())
        .find(|p|p.extension().and_then(|e|e.to_str())==Some("glb")).unwrap();
    let inspect = |file: &Path, clip: Option<&str>| {
        let mut cmd = Command::new(exe);
        cmd.current_dir(project).env_remove("GLOBBERATOR_TOOLS").arg("validate").arg("--glb").arg(file);
        if let Some(clip) = clip { cmd.args(["--clips", clip]); }
        let r = cmd.output().unwrap();
        let report: Value = serde_json::from_slice(&r.stdout).unwrap_or_else(|e|
            panic!("{e}: stdout={}; stderr={}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr)));
        (r.status.success(), report, String::from_utf8_lossy(&r.stderr).into_owned())
    };
    let (ok, v, err) = inspect(&glb, None);
    assert!(ok && v["valid"]==true && v["requiredClipsReadable"]==true, "{v} {err}");
    let (ok, v, err) = inspect(&glb, Some("__missing_named_clip__"));
    assert!(!ok && v["valid"]==true && v["requiredClipsReadable"]==false, "{v} {err}");
    assert_eq!(v["missingRequiredClips"], serde_json::json!(["__missing_named_clip__"]));
    let malformed = project.join("malformed.glb");
    fs::write(&malformed, b"not a GLB").unwrap();
    let (ok, v, err) = inspect(&malformed, None);
    assert!(!ok && v["valid"]==false, "{v} {err}");
    let diagnostics=v["validation"]["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics[0]["code"],"glb.magic");
    assert_eq!(diagnostics[0]["path"],"/header/magic");
    assert_eq!(diagnostics[0]["received"],serde_json::json!([110,111,116,32]));
    assert_eq!(diagnostics[0]["allowed"]["const"],serde_json::json!([103,108,84,70]));
    assert_eq!(fs::read(&malformed).unwrap(),b"not a GLB");
    assert!(!err.contains("Node.js") && !v.to_string().contains("Node.js"), "{v} {err}");

    let installed = project.join("installed").join(exe.file_name().unwrap());
    fs::create_dir(installed.parent().unwrap()).unwrap();
    fs::copy(exe, &installed).unwrap();
    let relocated = validated(&installed, project, None, "installed-out");
    assert_eq!(relocated["validatorDiagnostic"]["code"],"validator.notInstalled");
    assert_eq!(relocated["validatorDiagnostic"]["path"],"GLOBBERATOR_TOOLS");
    assert_eq!(relocated["errors"],0);
    if has_validator {
        assert_eq!(validated(&installed, project, Some(&tools), "configured"), original);
    }
    let invalid = validated(exe, project, Some(Path::new("missing tools")), "invalid");
    let diagnostic=&invalid["validatorDiagnostic"];
    assert_eq!(diagnostic["code"],"validator.toolsDirectory");
    assert_eq!(diagnostic["path"],"GLOBBERATOR_TOOLS");
    assert_eq!(diagnostic["received"],serde_json::json!(project.join("missing tools")));
    assert_eq!(diagnostic["allowed"]["directory"],true);
    assert_eq!((invalid["errors"].as_u64(), invalid["warnings"].as_u64()), (Some(0), Some(0)));
}
