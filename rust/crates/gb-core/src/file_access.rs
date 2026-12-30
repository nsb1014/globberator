//! File authority for a local MCP session (and its keep worker). No scope is
//! installed for the ordinary CLI. This is an application path guard, not an
//! OS sandbox: it does not defend against concurrent changes to the filesystem.
use std::{ffi::OsString, fs, io, path::{Component, Path, PathBuf}, sync::{Mutex, OnceLock}};

struct Scope {
    project: Option<PathBuf>,
    read_roots: Vec<PathBuf>,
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
    SCOPE.set(Scope { project, read_roots, denied: Mutex::new(None) })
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
    let read_roots = extra.iter().map(|p| directory(p).map_err(|e| invalid(format!("MCP read-only folder {}: {e}. {PROJECT_HINT}", p.display())))).collect::<io::Result<Vec<_>>>()?;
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
/// scratch under the system temporary folder.
pub fn temp_dir() -> PathBuf { project().map(|p| p.join(".globberator/tmp")).unwrap_or_else(std::env::temp_dir) }

// Scratch belongs to one invocation, not to a process ID or recipe name.
pub struct ScratchDir {
    path: PathBuf,
    remove: bool,
}

impl ScratchDir {
    /// Claim a new directory without ever reusing an existing one. On Unix,
    /// creation is private from the start; elsewhere inherit the parent ACL.
    pub fn new(parent: &Path) -> io::Result<Self> { Self::allocate(parent, "gb-run-") }

    fn allocate(parent: &Path, prefix: &str) -> io::Result<Self> {
        let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
        create_dir_all(parent)?;
        // Keep the user's path spelling in the returned filename (notably on
        // Windows). The parent and each new child are still authorized via
        // the canonical resolved path by create_dir_all and self::path.
        let parent = std::path::absolute(parent)?;
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        loop {
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = parent.join(format!("{prefix}{}-{stamp}-{n}", std::process::id()));
            // Already present entries are not ours, even if they are links.
            if fs::symlink_metadata(&path).is_ok() { continue; }
            self::path(&path, true)?;
            match builder.create(&path) {
                Ok(()) => return Ok(Self { path, remove: true }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }

    pub fn path(&self) -> &Path { &self.path }

    /// Only finished, returned outputs are retained. No subsequent invocation
    /// will adopt this directory, even if the process is interrupted.
    pub fn persist(mut self) -> PathBuf {
        self.remove = false;
        self.path.clone()
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        if self.remove { let _ = remove_dir_all(&self.path); }
    }
}

const POISONED_SCOPE: &str = "MCP file access refused: the access state is poisoned. Restart the MCP server before using file tools.";
pub fn begin_call() {
    if let Some(s) = SCOPE.get() {
        if let Ok(mut denied) = s.denied.lock() { *denied = None; }
        // A poisoned authorization state is not a new, empty permission set.
    }
}
pub fn denied() -> Option<String> {
    SCOPE.get().and_then(|s| match s.denied.lock() {
        Ok(denied) => denied.clone(),
        Err(_) => Some(POISONED_SCOPE.into()),
    })
}
fn refusal(scope: &Scope, path: &Path, write: bool, why: &str) -> io::Error {
    let project = scope.project.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "not configured".into());
    let message = format!("MCP file access refused ({} {}): {why}. Project: {project}. {PROJECT_HINT}", if write { "write" } else { "read" }, path.display());
    let Ok(mut first) = scope.denied.lock() else { return io::Error::new(io::ErrorKind::PermissionDenied, POISONED_SCOPE); };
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
    let mut again = false;
    loop {
        match fs::canonicalize(cursor) {
            Ok(mut base) => {
                for name in suffix.into_iter().rev() { base.push(name); }
                return Ok(base);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if let Ok(found) = fs::symlink_metadata(cursor) {
                    // Another process may have made this ordinary file since. A broken link stays one.
                    if !found.file_type().is_symlink() && !again { again = true; continue; }
                    return Err(invalid("unresolved filesystem link"));
                }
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
    if scope.denied.is_poisoned() { return Err(io::Error::new(io::ErrorKind::PermissionDenied, POISONED_SCOPE)); }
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

// All data filesystem I/O goes through these narrow functions. Preserve
// caller path spelling for reports/relative paths and the ordinary CLI.
fn asset_limit(p: &Path) -> u64 {
    if p.extension().is_some_and(|s| s.eq_ignore_ascii_case("glb")) { crate::asset_io::GLB_BYTES } else { crate::asset_io::DATA_BYTES }
}
pub fn read(p: impl AsRef<Path>) -> io::Result<Vec<u8>> { crate::asset_io::read(p.as_ref(), asset_limit(p.as_ref())) }
pub fn read_data(p: impl AsRef<Path>) -> io::Result<Vec<u8>> { crate::asset_io::read(p.as_ref(), crate::asset_io::DATA_BYTES) }
pub fn read_to_string(p: impl AsRef<Path>) -> io::Result<String> { String::from_utf8(crate::asset_io::read(p.as_ref(), crate::asset_io::DATA_BYTES)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)) }
pub fn open(p: impl AsRef<Path>) -> io::Result<fs::File> { path(&p, false)?; fs::File::open(p) }
pub fn metadata(p: impl AsRef<Path>) -> io::Result<fs::Metadata> { path(&p, false)?; fs::metadata(p) }
pub fn canonicalize(p: impl AsRef<Path>) -> io::Result<PathBuf> { path(&p, false)?; fs::canonicalize(p) }
pub fn read_dir(p: impl AsRef<Path>) -> io::Result<fs::ReadDir> { path(&p, false)?; fs::read_dir(p) }
pub fn create_dir(p: impl AsRef<Path>) -> io::Result<()> { path(&p, true)?; fs::create_dir(p) }
pub fn create_dir_all(p: impl AsRef<Path>) -> io::Result<()> { if p.as_ref().as_os_str().is_empty() { return Ok(()); } path(&p, true)?; fs::create_dir_all(p) }
pub fn create(p: impl AsRef<Path>) -> io::Result<fs::File> { path(&p, true)?; fs::File::create(p) }
pub fn create_new(p: impl AsRef<Path>) -> io::Result<fs::File> { path(&p, true)?; fs::File::create_new(p) }
const SAVE_PREFIX: &str = ".gb-saving-";
const SAVE_MARKER: &str = ".globberator-save-v1";
const STALE_SAVE: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

// Drop the OS lease before deleting the directory on Windows. A filesystem
// without locking still gets staging, but never a collectible ownership mark.
struct SaveStage { _lease: fs::File, scratch: ScratchDir }

impl SaveStage {
    fn new(parent: &Path) -> io::Result<Self> {
        use std::io::Write;
        let scratch = ScratchDir::allocate(parent, SAVE_PREFIX)?;
        let mut lease = create_new(scratch.path().join(SAVE_MARKER))?;
        if lease.try_lock().is_ok() { lease.write_all(b"A")?; }
        // Limit incidental work to one bounded scan per parent per process.
        // Staging never adopts old output folders.
        let mut seen = SAVED_PARENTS.get_or_init(Default::default).lock().unwrap();
        let first = seen.len() < 128 && seen.insert(parent.to_owned());
        drop(seen);
        if first { tidy_saves(parent, scratch.path()); }
        Ok(Self { _lease: lease, scratch })
    }
    fn path(&self) -> &Path { self.scratch.path() }
}

static SAVED_PARENTS: OnceLock<Mutex<std::collections::HashSet<PathBuf>>> = OnceLock::new();

fn save_name(s: &str) -> bool {
    let Some(s) = s.strip_prefix(SAVE_PREFIX) else { return false };
    let mut parts = s.split('-');
    let mut num = || parts.next().filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) && (*s == "0" || !s.starts_with('0')));
    num().and_then(|n| n.parse::<u32>().ok()).is_some()
        && num().and_then(|n| n.parse::<u128>().ok()).is_some()
        && num().and_then(|n| n.parse::<u64>().ok()).is_some() && parts.next().is_none()
}

fn plain_entry(meta: &fs::Metadata) -> bool {
    #[cfg(windows)] { use std::os::windows::fs::MetadataExt; if meta.file_attributes() & 0x400 != 0 { return false; } }
    !meta.is_symlink()
}

#[cfg(unix)]
fn ownership(meta: &fs::Metadata) -> (u32, u32) {
    use std::os::unix::fs::MetadataExt;
    (meta.uid(), meta.gid())
}

fn owned_by(meta: &fs::Metadata, current: &fs::Metadata) -> bool {
    #[cfg(unix)] {
        ownership(meta).0 == ownership(current).0
    }
    #[cfg(not(unix))] {
        let _ = (meta, current);
        true // marker plus lease; inherit parent ACL
    }
}

fn old_save(meta: &fs::Metadata) -> bool {
    meta.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > STALE_SAVE)
}

fn plain_owned_file(meta: &fs::Metadata, current: &fs::Metadata) -> bool {
    #[cfg(unix)] { use std::os::unix::fs::MetadataExt; if meta.nlink() != 1 { return false; } }
    plain_entry(meta) && meta.is_file() && owned_by(meta, current)
}

// Only collect our exact allocator/marker combination with an inactive OS
// lease. An unrelated folder or anything of unknown type is never collected.
// The parent is already canonically resolved and authorized in prepare_inner.
fn tidy_saves(parent: &Path, current: &Path) {
    use std::io::Read;
    let Ok(caller) = fs::symlink_metadata(current) else { return };
    let Ok(all) = fs::read_dir(parent) else { return };
    for entry in all.take(4096).flatten() {
        if !entry.file_name().to_str().is_some_and(save_name) { continue; }
        let dir = entry.path();
        if dir == current { continue; }
        let Ok(meta) = fs::symlink_metadata(&dir) else { continue };
        if !plain_entry(&meta) || !meta.is_dir() || !owned_by(&meta, &caller) || !old_save(&meta) { continue; }
        let marker = dir.join(SAVE_MARKER);
        let Ok(meta) = fs::symlink_metadata(&marker) else { continue };
        if !plain_owned_file(&meta, &caller) || meta.len() != 1 || !old_save(&meta) { continue; }
        let Ok(mut lease) = fs::OpenOptions::new().read(true).write(true).open(&marker) else { continue };
        let mut state = [0];
        if lease.try_lock().is_err() || lease.read_exact(&mut state).is_err() || state != *b"A" { continue; }
        // Known contents only: the marker and at most one staged ordinary
        // output. Never recursively collect foreign or linked children.
        let Ok(children) = fs::read_dir(&dir) else { continue };
        let mut count = 0;
        let known = children.into_iter().all(|entry| {
            let Ok(entry) = entry else { return false };
            let name = entry.file_name();
            if name == SAVE_MARKER { return true; }
            count += 1;
            count == 1 && (name == "output" || Path::new(&name).file_stem().is_some_and(|s| s == "output"))
                && fs::symlink_metadata(entry.path()).is_ok_and(|m| plain_owned_file(&m, &caller) && old_save(&m))
        });
        if known {
            drop(lease);
            let _ = remove_dir_all(&dir);
        }
    }
}

/// Complete an ordinary output in a private directory on its destination
/// filesystem, then publish once. Explicitly allowed existing files which
/// cannot be staged without changing access semantics retain direct I/O.
pub struct Output {
    requested: PathBuf,
    destination: PathBuf,
    staged: PathBuf,
    scratch: Option<SaveStage>,
    permissions: Option<fs::Permissions>,
    fresh: bool,
}

fn at_output(p: &Path, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("writing {}: {e}", p.display()))
}

fn existing() -> io::Error { io::Error::new(io::ErrorKind::AlreadyExists, "output already exists") }

impl Output {
    pub fn replace(p: impl AsRef<Path>) -> io::Result<Self> { Self::prepare(p.as_ref(), false) }
    pub fn new_file(p: impl AsRef<Path>) -> io::Result<Self> { Self::prepare(p.as_ref(), true) }

    fn prepare(p: &Path, fresh: bool) -> io::Result<Self> {
        Self::prepare_inner(p, fresh).map_err(|e| at_output(p, e))
    }

    fn prepare_inner(p: &Path, fresh: bool) -> io::Result<Self> {
        let checked = path(p, true)?;
        let mut existing_file = None;
        let mut destination = checked;
        if fresh {
            // A new-only argument must not follow even an allowed existing link.
            match fs::symlink_metadata(p) {
                Ok(_) => return Err(existing()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e),
            }
        } else {
            match fs::metadata(&destination) {
                Ok(meta) if meta.is_file() => {
                    destination = fs::canonicalize(&destination)?;
                    path(&destination, true)?;
                    // Preserve an existing file's access policy, rather than
                    // replacing a file that the original writer could not open.
                    drop(fs::OpenOptions::new().write(true).open(&destination)?);
                    existing_file = Some(meta);
                }
                Ok(_) => return Ok(Self::direct(p, destination)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    if fs::symlink_metadata(p).is_ok() {
                        // Unrestricted CLI dangling links have always used
                        // direct writes; MCP path() rejects unresolved links.
                        return Ok(Self::direct(p, destination));
                    }
                }
                Err(e) => return Err(e),
            }
        }
        let name = destination.file_name().ok_or_else(|| invalid("output needs a file name"))?.to_os_string();
        let parent = destination.parent().ok_or_else(|| invalid("output needs a parent"))?;
        // Do not create a missing destination parent that the former write
        // would have refused. Callers that create their outputs' dirs still do.
        let parent = fs::canonicalize(if parent.as_os_str().is_empty() { Path::new(".") } else { parent })?;
        destination = parent.join(&name);
        path(&destination, true)?;
        let scratch = match SaveStage::new(&parent) {
            Ok(scratch) => scratch,
            Err(e) if existing_file.is_some() && e.kind() == io::ErrorKind::PermissionDenied && denied().is_none() => {
                // The existing ordinary destination was already resolved,
                // authorized and opened writable. Some directories permit
                // writing that file but not creating siblings.
                return Ok(Self::direct(p, destination));
            }
            Err(e) => return Err(e),
        };
        #[cfg(unix)]
        if let Some(meta) = &existing_file {
            // The staged file and the marker inherit the same owner/group in
            // this private directory. Do not change either on replacement.
            if ownership(meta) != ownership(&scratch._lease.metadata()?) {
                return Ok(Self::direct(p, destination));
            }
        }
        let permissions = existing_file.map(|meta| meta.permissions());
        // Keep the extension (for the encoder's format detection), but
        // never use a discoverable artifact/manifest basename in scratch.
        let extension = if scoped() { destination.extension() } else { p.extension() };
        let mut staged = scratch.path().join("output");
        if let Some(ext) = extension { staged.set_extension(ext); }
        path(&staged, true)?;
        Ok(Self { requested: p.into(), destination, staged, scratch: Some(scratch), permissions, fresh })
    }

    fn direct(p: &Path, destination: PathBuf) -> Self {
        Self { requested: p.into(), staged: destination.clone(), destination, scratch: None, permissions: None, fresh: false }
    }

    /// A filename for a trusted encoder that opens and closes its own output.
    pub fn path(&self) -> &Path { &self.staged }

    /// Open the stream once; the caller must close it before publishing.
    pub fn create(&self) -> io::Result<fs::File> {
        let f = if self.scratch.is_some() { create_new(&self.staged) } else { create(&self.staged) };
        f.map_err(|e| at_output(&self.requested, e))
    }

    pub fn finish(self) -> io::Result<()> {
        let result = (|| {
            if self.scratch.is_none() { return Ok(()); }
            path(&self.staged, true)?;
            path(&self.destination, true)?;
            if let Some(mode) = &self.permissions { fs::set_permissions(&self.staged, mode.clone())?; }
            if self.fresh {
                publish_new(&self.staged, &self.destination, |a, b| fs::hard_link(a, b), |a, b| rename(a, b))
            } else {
                rename(&self.staged, &self.destination)
            }
        })();
        result.map_err(|e| at_output(&self.requested, e))
    }
}

fn publish_new(
    staged: &Path, destination: &Path,
    link: impl FnOnce(&Path, &Path) -> io::Result<()>,
    publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    match link(staged, destination) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
            // A filesystem or policy may forbid hard links. Exclusively
            // reserve the name even when the precise link failure is unknown.
            // Interruption after this claim can leave an empty file, never a
            // partly written artifact or clobber a prior output.
            drop(create_new(destination)?);
            if let Err(e) = publish(staged, destination) {
                let _ = remove_file(destination);
                return Err(e);
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn write_output(output: Output, bytes: &[u8], limit: u64) -> io::Result<()> {
    use std::io::Write;
    crate::asset_io::check_size(&output.requested, bytes.len() as u64, limit)?;
    let mut file = output.create()?;
    file.write_all(bytes).map_err(|e| at_output(&output.requested, e))?;
    drop(file);
    output.finish()
}

pub fn write(p: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> { let limit = asset_limit(p.as_ref()); write_output(Output::replace(p)?, bytes.as_ref(), limit) }
pub fn write_new(p: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> { let limit = asset_limit(p.as_ref()); write_output(Output::new_file(p)?, bytes.as_ref(), limit) }
pub fn write_data(p: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> { write_output(Output::replace(p)?, bytes.as_ref(), crate::asset_io::DATA_BYTES) }
pub fn write_new_data(p: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> { write_output(Output::new_file(p)?, bytes.as_ref(), crate::asset_io::DATA_BYTES) }
pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> { path(&from, true)?; path(&to, true)?; fs::rename(from, to) }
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
    fn typed_data_roundtrip_does_not_require_a_json_suffix() {
        let dir=ScratchDir::new(&std::env::temp_dir()).unwrap();
        let path=dir.path().join("recipe.glb");
        let json=br#"{"name":"small"}"#;
        write_new_data(&path,json).unwrap();
        assert_eq!(read_data(&path).unwrap(),json);
        write_data(&path,json).unwrap();
        // An injected small bound proves the same checked write path preserves
        // the previous complete file on one-byte refusal, independently of its suffix.
        let n=json.len() as u64;
        write_output(Output::replace(&path).unwrap(),json,n).unwrap();
        assert!(write_output(Output::replace(&path).unwrap(),json,n-1).is_err());
        assert!(crate::asset_io::read(&path,n-1).is_err());
        assert_eq!(read_data(&path).unwrap(),json);
    }

    #[test]
    fn scratch_folders_have_separate_lifetimes() {
        let tree = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let first = ScratchDir::new(tree.path()).unwrap();
        let stale = first.persist();
        fs::write(stale.join("note"), b"previous").unwrap();
        let a = ScratchDir::new(tree.path()).unwrap();
        let b = ScratchDir::new(tree.path()).unwrap();
        let pa = a.path().to_path_buf();
        let pb = b.path().to_path_buf();
        assert_ne!(pa, pb);
        assert_ne!(pa, stale);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&pa).unwrap().permissions().mode() & 0o077, 0);
        }
        drop(a);
        assert!(!pa.exists());
        assert!(pb.is_dir());
        assert_eq!(fs::read(stale.join("note")).unwrap(), b"previous");
        drop(b);
        assert!(!pb.exists());
        assert!(stale.is_dir());
    }

    #[test]
    fn ordinary_outputs_publish_only_complete_bytes() {
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let final_path = dir.path().join("asset.bin");
        fs::write(&final_path, b"old").unwrap();
        let pending = Output::replace(&final_path).unwrap();
        let scratch = pending.path().parent().unwrap().to_path_buf();
        fs::write(pending.path(), b"partial").unwrap();
        assert_eq!(fs::read(&final_path).unwrap(), b"old");
        drop(pending);
        assert!(!scratch.exists());
        assert_eq!(fs::read(&final_path).unwrap(), b"old");
        write(&final_path, b"new complete").unwrap();
        assert_eq!(fs::read(&final_path).unwrap(), b"new complete");

        let fresh = dir.path().join("fresh.bin");
        let pending = Output::new_file(&fresh).unwrap();
        fs::write(pending.path(), b"partial").unwrap();
        drop(pending);
        assert!(!fresh.exists());
        write_new(&fresh, b"new").unwrap();
        assert_eq!(write_new(&fresh, b"replacement").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&fresh).unwrap(), b"new");
    }

    #[test]
    fn interrupted_output_child() {
        // Invoked only by the following isolated subprocess test.
        let Some(root) = std::env::var_os("GB_ATOMIC_OUTPUT_TEST_CHILD") else { return; };
        let root = PathBuf::from(root);
        let pending = Output::replace(root.join("final")).unwrap();
        fs::write(pending.path(), b"incomplete").unwrap();
        fs::write(root.join("ready"), b"ready").unwrap();
        // Parent kills this test process while it owns the private stage.
        std::thread::sleep(std::time::Duration::from_secs(15));
        drop(pending);
    }

    #[test]
    fn interrupted_writer_leaves_last_complete_file() {
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let final_path = dir.path().join("final");
        fs::write(&final_path, b"old complete").unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "file_access::tests::interrupted_output_child"])
            .env("GB_ATOMIC_OUTPUT_TEST_CHILD", dir.path())
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn().unwrap();
        let start = Instant::now();
        while !dir.path().join("ready").exists() && start.elapsed() < Duration::from_secs(5) {
            if child.try_wait().unwrap().is_some() { break; }
            std::thread::sleep(Duration::from_millis(10));
        }
        let ready = dir.path().join("ready").exists();
        let _ = child.kill();
        let _ = child.wait();
        assert!(ready);
        assert_eq!(fs::read(&final_path).unwrap(), b"old complete");
        write(&final_path, b"new complete").unwrap();
        assert_eq!(fs::read(&final_path).unwrap(), b"new complete");
    }

    #[test]
    fn no_clobber_late_conflict_and_unsupported_link_fallback() {
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let staged = dir.path().join("staged");
        let final_path = dir.path().join("final");
        fs::write(&staged, b"complete").unwrap();
        fs::write(&final_path, b"other").unwrap();
        let unsupported = |_: &Path, _: &Path| Err(io::Error::new(io::ErrorKind::Unsupported, "test"));
        assert_eq!(publish_new(&staged, &final_path, unsupported, |_, _| panic!("unexpected rename")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&final_path).unwrap(), b"other");
        fs::remove_file(&final_path).unwrap();
        let neighbor = dir.path().join("neighbor");
        fs::write(&neighbor, b"neighbor").unwrap();
        let failed = publish_new(&staged, &final_path, unsupported, |_, _| Err(io::Error::other("test rename failure")));
        assert!(failed.is_err() && !final_path.exists());
        assert_eq!(fs::read(&neighbor).unwrap(), b"neighbor");
        publish_new(&staged, &final_path, unsupported, |a,b| fs::rename(a,b)).unwrap();
        assert_eq!(fs::read(&final_path).unwrap(), b"complete");
        let denied_link = |_: &Path, _: &Path| Err(io::Error::new(io::ErrorKind::PermissionDenied, "link policy test"));
        let staged = dir.path().join("another_stage");
        fs::write(&staged, b"other payload").unwrap();
        assert_eq!(publish_new(&staged, &final_path, denied_link, |_, _| panic!("no rename")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&final_path).unwrap(), b"complete");
        let absent = dir.path().join("absent");
        publish_new(&staged, &absent, denied_link, |a,b| fs::rename(a,b)).unwrap();
        assert_eq!(fs::read(&absent).unwrap(), b"other payload");
        let late = dir.path().join("late");
        let pending = Output::new_file(&late).unwrap();
        fs::write(pending.path(), b"candidate").unwrap();
        fs::write(&late, b"other").unwrap();
        assert_eq!(pending.finish().unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&late).unwrap(), b"other");
    }

    #[cfg(unix)]
    #[test]
    fn writable_file_in_nonwritable_directory_keeps_direct_io() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let parent = dir.path().join("readonly_parent");
        fs::create_dir(&parent).unwrap();
        let target = parent.join("asset.bin");
        let missing = parent.join("missing.bin");
        fs::write(&target, b"old").unwrap();
        let original = fs::metadata(&target).unwrap().ino();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).unwrap();
        // Privileged users may bypass directory permissions. Don't claim
        // this branch was exercised if the control can create a sibling.
        let control = fs::create_dir(parent.join("control"));
        let result = if control.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied) {
            let output = Output::replace(&target).unwrap();
            let direct = output.path() == fs::canonicalize(&target).unwrap() && output.scratch.is_none();
            let replaced = write_output(output, b"new",crate::asset_io::DATA_BYTES);
            let refused = Output::new_file(&missing).err().map(|e| e.kind());
            let missing_replace = Output::replace(&missing).err().map(|e| e.kind());
            Some((direct, replaced, refused, missing_replace))
        } else { None };
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
        if let Some((direct, replaced, refused, missing_replace)) = result {
            assert!(direct);
            replaced.unwrap();
            assert_eq!(refused, Some(io::ErrorKind::PermissionDenied));
            assert_eq!(missing_replace, Some(io::ErrorKind::PermissionDenied));
            assert_eq!(fs::metadata(&target).unwrap().ino(), original);
            assert_eq!(fs::read(&target).unwrap(), b"new");
            assert!(!missing.exists());
            eprintln!("nonprivileged directory fallback exercised");
        } else {
            assert!(control.is_ok());
            eprintln!("privileged context bypassed directory permission control");
        }
    }

    #[test]
    fn stage_unwind_leaves_previous_file_and_removes_owned_stage() {
        use std::io::Write;
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let dest = dir.path().join("prior.json");
        fs::write(&dest, b"complete").unwrap();
        let fail = std::panic::catch_unwind(|| {
            let output = Output::replace(&dest).unwrap();
            assert!(output.scratch.is_some());
            output.create().unwrap().write_all(b"partial").unwrap();
            panic!("test unwind during staged save");
        });
        assert!(fail.is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"complete");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        write(&dest, b"next").unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"next");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn poisoned_scope_child() {
        let Some(dir) = std::env::var_os("GB_TEST_POISONED_SCOPE_CHILD") else { return; };
        let root = PathBuf::from(dir);
        install(Some(directory(&root).unwrap()), vec![]).unwrap();
        assert!(path(root.join("allowed.json"), false).is_ok());
        let stopped = std::panic::catch_unwind(|| {
            let _held = SCOPE.get().unwrap().denied.lock().unwrap();
            panic!("test unwind while holding access state");
        });
        assert!(stopped.is_err());
        begin_call();
        assert_eq!(denied().as_deref(), Some(POISONED_SCOPE));
        for write in [false, true] {
            assert_eq!(path(root.join("allowed.json"), write).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        }
    }

    #[test]
    fn poisoned_scope_fails_closed_in_isolated_process() {
        let root = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "file_access::tests::poisoned_scope_child"])
            .env("GB_TEST_POISONED_SCOPE_CHILD", root.path()).status().unwrap();
        assert!(child.success());
    }

    #[test]
    fn stage_cleanup_only_collects_old_marked_inactive_outputs() {
        use std::time::{Duration, SystemTime};
        fn age_dir(p: &Path, t: SystemTime) {
            #[cfg(windows)] let file = {
                use std::os::windows::fs::OpenOptionsExt;
                fs::File::options().access_mode(0x100).custom_flags(0x02000000).open(p).unwrap()
            };
            #[cfg(not(windows))] let file = fs::File::open(p).unwrap();
            file.set_modified(t).unwrap();
        }
        let root = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let root = root.path();
        let old = SystemTime::now() - Duration::from_secs(25 * 3600);
        let aged = |p: &Path| {
            fs::File::options().write(true).open(p.join(SAVE_MARKER)).unwrap().set_modified(old).unwrap();
            fs::File::options().write(true).open(p.join("output")).unwrap().set_modified(old).unwrap();
            age_dir(p, old);
        };
        let allocate = || {
            let s = SaveStage::new(root).unwrap();
            fs::write(s.path().join("output"), b"partial").unwrap();
            s
        };
        let archive = |s: SaveStage| {
            let SaveStage { _lease, scratch } = s;
            let path = scratch.persist();
            drop(_lease);
            path
        };
        let stopped = archive(allocate()); aged(&stopped);
        let live = allocate(); aged(live.path());
        let recent = archive(allocate());
        let unknown = archive(allocate());
        fs::write(unknown.join("note"), b"not ours").unwrap(); aged(&unknown);
        let no_marker = root.join(".gb-saving-1-2-3");
        fs::create_dir(&no_marker).unwrap(); age_dir(&no_marker, old);
        let wrong = root.join(".gb-saving-caller");
        fs::create_dir(&wrong).unwrap();
        fs::write(wrong.join(SAVE_MARKER), b"A").unwrap(); fs::write(wrong.join("output"), b"x").unwrap();
        aged(&wrong);
        let wrong_state = archive(allocate());
        fs::write(wrong_state.join(SAVE_MARKER), b"?").unwrap(); aged(&wrong_state);
        let legacy = root.join("gb-run-1-2-3");
        fs::create_dir(&legacy).unwrap(); age_dir(&legacy, old);
        #[cfg(unix)] {
            use std::os::unix::fs::symlink;
            let linked = root.join(".gb-saving-4-5-6");
            symlink(&stopped, &linked).unwrap();
            let marker_link = root.join(".gb-saving-7-8-9");
            fs::create_dir(&marker_link).unwrap();
            symlink(recent.join(SAVE_MARKER), marker_link.join(SAVE_MARKER)).unwrap();
            age_dir(&marker_link, old);
            let linked_output = archive(allocate());
            fs::remove_file(linked_output.join("output")).unwrap();
            symlink(recent.join("output"), linked_output.join("output")).unwrap();
            aged(&linked_output);
            tidy_saves(root, recent.as_path());
            assert!(linked.is_symlink() && marker_link.join(SAVE_MARKER).is_symlink() && linked_output.join("output").is_symlink());
        }
        tidy_saves(root, recent.as_path());
        assert!(!stopped.exists());
        assert!(live.path().is_dir() && recent.is_dir() && unknown.is_dir() && no_marker.is_dir() && wrong.is_dir() && wrong_state.is_dir() && legacy.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn ordinary_link_and_mode_semantics() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let file = dir.path().join("real");
        let hard = dir.path().join("hard");
        let sym = dir.path().join("sym");
        fs::write(&file, b"before").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        fs::hard_link(&file, &hard).unwrap();
        symlink(&file, &sym).unwrap();
        write(&sym, b"after").unwrap();
        assert!(fs::symlink_metadata(&sym).unwrap().is_symlink());
        assert_eq!(fs::read(&sym).unwrap(), b"after");
        assert_eq!(fs::read(&hard).unwrap(), b"before");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o640);
        let regular = dir.path().join("regular");
        let staged = dir.path().join("new");
        fs::write(&regular, b"x").unwrap();
        write_new(&staged, b"x").unwrap();
        assert_eq!(fs::metadata(&regular).unwrap().permissions().mode() & 0o777, fs::metadata(&staged).unwrap().permissions().mode() & 0o777);
    }

    #[cfg(windows)]
    #[test]
    fn locked_destination_stays_complete() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let final_path = dir.path().join("locked.bin");
        fs::write(&final_path, b"old").unwrap();
        let pending = Output::replace(&final_path).unwrap();
        fs::write(pending.path(), b"new").unwrap();
        // Allow reading and writing but not deletion/replacement.
        let held = fs::OpenOptions::new().read(true).share_mode(3).open(&final_path).unwrap();
        let err = pending.finish().unwrap_err();
        assert!(err.to_string().contains("locked.bin"));
        drop(held);
        assert_eq!(fs::read(&final_path).unwrap(), b"old");
    }

    #[test]
    fn a_filesystem_root_is_not_an_implicit_project() {
        #[cfg(windows)] let root = PathBuf::from(r"C:\");
        #[cfg(not(windows))] let root = PathBuf::from("/");
        assert!(implicit_project(root, std::iter::empty()).is_none());
    }
}

#[cfg(all(test, unix))]
mod appearing {
    use super::*;
    /// Two servers can start in one project and both write its first files.
    #[test]
    fn a_file_that_appears_while_its_path_is_resolved_is_not_a_link() {
        let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let dir = scratch.path();
        let files: Vec<_> = (0..20_000).map(|i| dir.join(i.to_string())).collect();
        // One side makes each file once while the other keeps asking for it.
        let refused = std::thread::scope(|s| {
            s.spawn(|| for f in &files { fs::write(f, b"*").unwrap(); });
            let mut refused = vec![];
            for f in &files { loop { if let Err(e) = resolve(f) { refused.push(e.to_string()); } if f.exists() { break; } } }
            refused
        });
        assert!(refused.is_empty(), "{} refused, first: {}", refused.len(), refused[0]);
        std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("broken")).unwrap();
        for p in ["broken", "broken/inside"] { assert!(resolve(&dir.join(p)).unwrap_err().to_string().contains("unresolved filesystem link")); }
    }
}
