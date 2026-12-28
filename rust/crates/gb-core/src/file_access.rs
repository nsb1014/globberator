//! File authority for a local MCP session (and its keep worker). No scope is
//! installed for the ordinary CLI. This is an application path guard, not an
//! OS sandbox: it does not defend against concurrent changes to the filesystem.
use std::{collections::BTreeSet, ffi::OsString, fs, io, path::{Component, Path, PathBuf}, sync::{Mutex, OnceLock}};

struct Scope {
    project: Option<PathBuf>,
    read_roots: Vec<PathBuf>,
    pictures: Mutex<BTreeSet<PathBuf>>,
    denied: Mutex<Option<String>>,
}
static SCOPE: OnceLock<Scope> = OnceLock::new();
const PROJECT_HINT: &str = "Set GLOBBERATOR_PROJECT to the absolute project folder (or launch globberator mcp --project DIR). Extra read-only folders can be configured at launch with --read-root DIR or GLOBBERATOR_READ_ROOTS.";
const WORKER: &str = "GLOBBERATOR_INTERNAL_MCP_WORKER";

fn invalid(message: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message.into()) }
fn directory(path: &Path) -> io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    if !path.is_dir() { return Err(invalid(format!("{} is not a directory", path.display()))); }
    Ok(path)
}

fn implicit_project(cwd: PathBuf, homes: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    if cwd.parent().is_none() || homes.filter_map(|p| fs::canonicalize(p).ok()).any(|p| p.starts_with(&cwd)) { None } else { Some(cwd) }
}

fn install(project: Option<PathBuf>, read_roots: Vec<PathBuf>) -> io::Result<()> {
    if let Some(p) = &project { std::env::set_current_dir(p)?; }
    SCOPE.set(Scope { project, read_roots, pictures: Mutex::new(BTreeSet::new()), denied: Mutex::new(None) })
        .map_err(|_| invalid("MCP project already initialized"))
}

/// Only launch options and the launching environment grant filesystem access.
/// Keep startup usable for help/discovery even if the default folder is broad.
pub fn initialize_mcp(args: &[String]) -> io::Result<()> {
    let mut project = None;
    let mut extra = std::env::var_os("GLOBBERATOR_READ_ROOTS").map(|v| std::env::split_paths(&v).collect::<Vec<_>>()).unwrap_or_default();
    let mut args = args.iter();
    while let Some(key) = args.next() {
        let value = args.next().filter(|v| !v.starts_with("--")).ok_or_else(|| invalid(format!("{key} needs a directory. {PROJECT_HINT}")))?;
        match key.as_str() {
            "--project" if project.is_none() => project = Some(PathBuf::from(value)),
            "--read-root" => extra.push(value.into()),
            _ => return Err(invalid(format!("unknown or repeated MCP launch option {key}. {PROJECT_HINT}"))),
        }
    }
    let cwd = directory(&std::env::current_dir()?)?;
    let project = match project.or_else(|| std::env::var_os("GLOBBERATOR_PROJECT").map(PathBuf::from)) {
        Some(p) => Some(directory(&p).map_err(|e| invalid(format!("MCP project {}: {e}. {PROJECT_HINT}", p.display())))?),
        None => implicit_project(cwd, ["HOME", "USERPROFILE"].into_iter().filter_map(std::env::var_os).map(PathBuf::from).chain(std::env::home_dir())),
    };
    let read_roots = extra.iter().map(|p| directory(p)).collect::<io::Result<Vec<_>>>()?;
    install(project, read_roots)
}

/// The parent server passes the already-resolved policy to its own worker.
/// The normal CLI never reads this internal value except on the worker route.
pub fn worker_command(command: &mut std::process::Command) -> io::Result<()> {
    if let Some(scope) = SCOPE.get() {
        let encoded = serde_json::to_string(&(&scope.project, &scope.read_roots)).map_err(|e| invalid(e.to_string()))?;
        command.env(WORKER, encoded);
    } else { command.env_remove(WORKER); }
    Ok(())
}
pub fn initialize_worker() -> io::Result<()> {
    let Some(value) = std::env::var_os(WORKER) else { return Ok(()) };
    let (project, reads): (Option<PathBuf>, Vec<PathBuf>) = serde_json::from_str(&value.to_string_lossy()).map_err(|e| invalid(e.to_string()))?;
    install(project.as_deref().map(directory).transpose()?, reads.iter().map(|p| directory(p)).collect::<io::Result<_>>()?)
}

pub fn scoped() -> bool { SCOPE.get().is_some() }
pub fn project() -> Option<PathBuf> { SCOPE.get().and_then(|s| s.project.clone()) }
/// Use workspace-contained scratch outputs when scoped; keep direct CLI
/// behavior unchanged. Temp-file naming and publication are separate work.
pub fn temp_dir() -> PathBuf { project().map(|p| p.join(".globberator/tmp")).unwrap_or_else(std::env::temp_dir) }

pub fn begin_call() {
    if let Some(s) = SCOPE.get() { s.pictures.lock().unwrap().clear(); *s.denied.lock().unwrap() = None; }
}
pub fn denied() -> Option<String> { SCOPE.get().and_then(|s| s.denied.lock().unwrap().clone()) }
fn refusal(scope: &Scope, path: &Path, write: bool, why: &str) -> io::Error {
    let project = scope.project.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "not configured".into());
    let message = format!("MCP file access refused ({} {}): {why}. Project: {project}. {PROJECT_HINT}", if write { "write" } else { "read" }, path.display());
    let mut first = scope.denied.lock().unwrap();
    if first.is_none() { *first = Some(message.clone()); }
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

/// Resolve existing path links, or a new path under its nearest real parent.
/// An unresolved link is not a new file. A missing component followed by a
/// parent component is ambiguous, so refuse it instead of normalizing it.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt;
        let bytes = path.as_os_str().as_bytes();
        if bytes.starts_with(b"\\") || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':') {
            return Err(invalid("foreign absolute or drive-relative path"));
        }
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        // Drive-relative, device and alternate stream paths are not ordinary
        // project files. Keep absolute drive/UNC paths (including canonical
        // verbatim forms) and normal relative paths.
        if path.has_root() && !path.is_absolute() || matches!(path.components().next(), Some(Component::Prefix(_))) && !path.is_absolute() {
            return Err(invalid("ambiguous drive-relative or rooted path"));
        }
        for c in path.components() {
            match c {
                Component::Prefix(prefix) if matches!(prefix.kind(), Prefix::DeviceNS(_) | Prefix::Verbatim(_)) => return Err(invalid("device path")),
                Component::Normal(s) => {
                    let s = s.to_string_lossy();
                    let first = s.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
                    let numbered = ["COM", "LPT"].iter().any(|p| first.strip_prefix(*p).is_some_and(|n| ["1","2","3","4","5","6","7","8","9","¹","²","³"].contains(&n)));
                    if s.contains(':') || s.ends_with(['.', ' ']) || numbered || matches!(first.as_str(), "CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$") { return Err(invalid("not an ordinary Windows file name")); }
                }
                _ => {}
            }
        }
    }
    let absolute = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir()?.join(path) };
    let mut cursor = absolute.as_path();
    let mut suffix: Vec<OsString> = vec![];
    loop {
        match fs::canonicalize(cursor) {
            Ok(mut base) => {
                for name in suffix.into_iter().rev() { base.push(name); }
                return Ok(base);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if fs::symlink_metadata(cursor).is_ok() { return Err(invalid("unresolved filesystem link")); }
                match cursor.components().next_back() {
                    Some(Component::Normal(name)) => suffix.push(name.to_os_string()),
                    _ => return Err(invalid("unresolved parent or root")),
                }
                cursor = cursor.parent().ok_or_else(|| invalid("no existing parent"))?;
            }
            Err(e) => return Err(e),
        }
    }
}

/// One check for both direct arguments and paths found inside files. Existing
/// links must land in the same permitted roots; new outputs resolve their
/// existing parents. Don't open devices or pipes through asset tools.
pub fn path(path: impl AsRef<Path>, write: bool) -> io::Result<PathBuf> {
    let path = path.as_ref();
    let Some(scope) = SCOPE.get() else { return Ok(path.to_path_buf()) };
    let Some(project) = scope.project.as_ref() else { return Err(refusal(scope, path, write, "configure a project before using file tools")) };
    let real = resolve(path).map_err(|e| refusal(scope, path, write, &e.to_string()))?;
    if !real.starts_with(project) && (write || !scope.read_roots.iter().any(|p| real.starts_with(p))) {
        return Err(refusal(scope, path, write, "outside allowed folders"));
    }
    if let Ok(meta) = fs::metadata(&real) {
        if !meta.is_file() && !meta.is_dir() { return Err(refusal(scope, path, write, "not a regular file or directory")); }
    }
    Ok(real)
}

fn remember_picture(real: PathBuf) {
    if let Some(s) = SCOPE.get() { if real.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")) { s.pictures.lock().unwrap().insert(real); } }
}
/// Only attach pictures this tool invocation actually wrote. A report may
/// name a previous output for reference, but cannot ask the server to open it.
pub fn picture(pathname: &Path) -> Option<Vec<u8>> {
    if let Some(s) = SCOPE.get() {
        let real = resolve(pathname).ok()?;
        if !s.pictures.lock().unwrap().contains(&real) { return None; }
        let bytes = read(pathname).ok()?;
        bytes.starts_with(b"\x89PNG\r\n\x1a\n").then_some(bytes)
    } else { fs::read(pathname).ok() }
}

// All data filesystem I/O goes through these narrow functions. Preserve
// caller path spelling for reports/relative paths and the ordinary CLI.
pub fn read(p: impl AsRef<Path>) -> io::Result<Vec<u8>> { path(&p, false)?; fs::read(p) }
pub fn read_to_string(p: impl AsRef<Path>) -> io::Result<String> { path(&p, false)?; fs::read_to_string(p) }
pub fn open(p: impl AsRef<Path>) -> io::Result<fs::File> { path(&p, false)?; fs::File::open(p) }
pub fn metadata(p: impl AsRef<Path>) -> io::Result<fs::Metadata> { path(&p, false)?; fs::metadata(p) }
pub fn canonicalize(p: impl AsRef<Path>) -> io::Result<PathBuf> { path(&p, false)?; fs::canonicalize(p) }
pub fn read_dir(p: impl AsRef<Path>) -> io::Result<fs::ReadDir> { path(&p, false)?; fs::read_dir(p) }
pub fn create_dir(p: impl AsRef<Path>) -> io::Result<()> { path(&p, true)?; fs::create_dir(p) }
pub fn create_dir_all(p: impl AsRef<Path>) -> io::Result<()> { if p.as_ref().as_os_str().is_empty() { return Ok(()); } path(&p, true)?; fs::create_dir_all(p) }
pub fn create(p: impl AsRef<Path>) -> io::Result<fs::File> { let real = path(&p, true)?; let f = fs::File::create(p)?; remember_picture(real); Ok(f) }
pub fn create_new(p: impl AsRef<Path>) -> io::Result<fs::File> { let real = path(&p, true)?; let f = fs::File::create_new(p)?; remember_picture(real); Ok(f) }
pub fn write(p: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> { let real = path(&p, true)?; fs::write(p, bytes)?; remember_picture(real); Ok(()) }
pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> { path(&from, true)?; let real = path(&to, true)?; fs::rename(from, to)?; remember_picture(real); Ok(()) }
pub fn remove_file(p: impl AsRef<Path>) -> io::Result<()> { path(&p, true)?; fs::remove_file(p) }
pub fn remove_dir_all(p: impl AsRef<Path>) -> io::Result<()> { path(&p, true)?; fs::remove_dir_all(p) }
pub fn remove_dir(p: impl AsRef<Path>) -> io::Result<()> { path(&p, true)?; fs::remove_dir(p) }

pub fn exists(p: impl AsRef<Path>) -> bool { metadata(p).is_ok() }
pub fn is_file(p: impl AsRef<Path>) -> bool { metadata(p).is_ok_and(|m| m.is_file()) }
pub fn is_dir(p: impl AsRef<Path>) -> bool { metadata(p).is_ok_and(|m| m.is_dir()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_filesystem_root_is_not_an_implicit_project() {
        #[cfg(windows)] let root = PathBuf::from(r"C:\");
        #[cfg(not(windows))] let root = PathBuf::from("/");
        assert!(implicit_project(root, std::iter::empty()).is_none());
    }
}
