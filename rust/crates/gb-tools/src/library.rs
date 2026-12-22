//! Where the animation studies and the viewer page live.
use std::path::PathBuf;

/// The folder holding `library/` (env GLOBBERATOR_HOME, the exe's ancestors, or the source tree).
pub fn home() -> PathBuf {
    if let Ok(d) = std::env::var("GLOBBERATOR_HOME") { return PathBuf::from(d); }
    if let Ok(exe) = std::env::current_exe() {
        for a in exe.ancestors() { if a.join("library/animations").is_dir() { return a.to_path_buf(); } }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The library folder itself (env GLOBBERATOR_LIBRARY, else under `home`).
pub fn root() -> PathBuf {
    std::env::var_os("GLOBBERATOR_LIBRARY").map(PathBuf::from).unwrap_or_else(|| home().join("library"))
}
