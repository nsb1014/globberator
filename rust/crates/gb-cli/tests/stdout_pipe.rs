//! CLI output closes quietly only for an actual broken pipe.
use std::{fs, process::{Command, Stdio}};
const BIN: &str = env!("CARGO_BIN_EXE_globberator");

#[test]
fn closed_stdout_pipe_is_quiet_for_text_and_json() {
    let dir = std::env::temp_dir().join(format!("gb-cli-pipe-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let recipe = gb_tools::ops::new_recipe("pipe", "blank").unwrap();
    fs::write(dir.join("model.json"), serde_json::to_vec(&recipe).unwrap()).unwrap();
    for args in [
        &["help", "motion", "fit"][..], &["help"][..], &["find", "feet", "slide"][..],
        &["describe", "model.json"][..], &["--version"][..], &[][..],
    ] {
        // Close the reading end before spawning: no race with short output.
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let out = Command::new(BIN).current_dir(&dir).args(args)
            .stdout(Stdio::from(writer)).stderr(Stdio::piped()).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        assert!(out.stderr.is_empty(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }
    let usage = Command::new(BIN).current_dir(&dir).output().unwrap();
    assert_eq!(usage.status.code(), Some(2), "normal no-argument usage still exits 2");
    assert!(!usage.stdout.is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(target_os="linux")]
#[test]
fn other_stdout_write_errors_do_not_become_success() {
    let full = fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
    let out = Command::new(BIN).arg("--version").stdout(Stdio::from(full))
        .stderr(Stdio::piped()).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert!(error["error"].as_str().unwrap().contains("write stdout"), "{error}");
}
