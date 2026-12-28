//! Only unnamed recipe checks own retained results. A validator, a cache
//! publisher, and an explicit output folder never make this ownership marker.
use gb_core::file_access::{self as access, ScratchDir};
use std::{fs::{self, File}, io::{self, Read, Seek, Write}, path::Path, time::Duration};

const LEASE: &str = ".globberator-plain-check-v1";
const KEEP: usize = 8;
const HOUR: Duration = Duration::from_secs(3600);

// The lease drops before ScratchDir so failure cleanup also works on Windows.
pub(crate) struct CheckOutput { lease: File, scratch: ScratchDir }

impl CheckOutput {
    pub(crate) fn new() -> io::Result<Self> { Self::under(&access::temp_dir()) }

    fn under(root: &Path) -> io::Result<Self> {
        let scratch = ScratchDir::new(root)?;
        let mut lease = access::create_new(scratch.path().join(LEASE))?;
        // Some filesystems don't support locking. Leave their incomplete
        // marker unrecognized instead of guessing when a writer is dead.
        if lease.try_lock().is_ok() { lease.write_all(b"A")?; }
        Ok(Self { lease, scratch })
    }

    pub(crate) fn path(&self) -> &Path { self.scratch.path() }

    pub(crate) fn persist(self) {
        let Self { mut lease, scratch } = self;
        // Even if a bookkeeping write fails, return this successful check.
        let _ = lease.rewind().and_then(|()| lease.write_all(b"F"));
        let p = scratch.persist();
        drop(lease);
        if let Some(parent) = p.parent() { tidy(parent, &p); }
    }
}

fn run_name(s: &str) -> bool {
    let Some(s) = s.strip_prefix("gb-run-") else { return false };
    let mut parts = s.split('-');
    let mut num = || parts.next().filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) && (*s == "0" || !s.starts_with('0')));
    num().and_then(|n| n.parse::<u32>().ok()).is_some()
        && num().and_then(|n| n.parse::<u128>().ok()).is_some()
        && num().and_then(|n| n.parse::<u64>().ok()).is_some() && parts.next().is_none()
}

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)] { use std::os::windows::fs::MetadataExt; if meta.file_attributes() & 0x400 != 0 { return false; } }
    !meta.is_symlink()
}

#[cfg(unix)]
fn owner(meta: &fs::Metadata) -> u32 { use std::os::unix::fs::MetadataExt; meta.uid() }

/// Best-effort cleanup only in the launch-selected default scratch location.
/// Never collect an unmarked directory, a link or an entry of unknown type.
fn tidy(parent: &Path, current: &Path) {
    #[cfg(unix)] let Ok(caller) = fs::symlink_metadata(current).map(|m| owner(&m)) else { return };
    let Ok(all) = access::read_dir(parent) else { return };
    let mut finished = vec![];
    for e in all.flatten() {
        if !e.file_name().to_str().is_some_and(run_name) { continue; }
        let p = e.path();
        let Ok(dir) = fs::symlink_metadata(&p) else { continue };
        if !plain(&dir) || !dir.is_dir() { continue; }
        #[cfg(unix)] if owner(&dir) != caller { continue; }
        let marker = p.join(LEASE);
        let Ok(meta) = fs::symlink_metadata(&marker) else { continue };
        if !plain(&meta) || !meta.is_file() || meta.len() != 1 { continue; }
        #[cfg(unix)] if owner(&meta) != caller { continue; }
        let Ok(mut f) = access::open(&marker) else { continue };
        let mut state = [0];
        if f.read_exact(&mut state).is_err() { continue; }
        let Ok(time) = f.metadata().and_then(|m| m.modified()) else { continue };
        let Ok(age) = time.elapsed() else { continue };
        match state[0] {
            b'F' => finished.push((time, p)),
            b'A' if age > 24 * HOUR && dir.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > 24 * HOUR) => {
                // Active checks keep this lock no matter how long they run.
                // Existing scratch directories are never adopted by writers.
                if f.try_lock().is_ok() && f.rewind().and_then(|()| f.read_exact(&mut state)).is_ok() && state == *b"A" {
                    drop(f);
                    let _ = access::remove_dir_all(p);
                }
            }
            _ => {}
        }
    }
    finished.sort_unstable_by(|a, b| b.cmp(a));
    for (time, p) in finished.into_iter().skip(KEEP) {
        if p != current && time.elapsed().is_ok_and(|a| a > HOUR) { let _ = access::remove_dir_all(p); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn age_dir(p: &Path, t: SystemTime) {
        #[cfg(windows)]
        let dir = {
            use std::os::windows::fs::OpenOptionsExt;
            File::options().access_mode(0x100).custom_flags(0x02000000).open(p).unwrap()
        };
        #[cfg(not(windows))] let dir = File::open(p).unwrap();
        dir.set_modified(t).unwrap();
    }

    #[test]
    fn keep_recent_results_and_only_collect_stopped_owned_checks() {
        let root = ScratchDir::new(&access::temp_dir()).unwrap();
        let root = root.path();
        let ago = |hours: u32| SystemTime::now() - hours * HOUR;
        let completed: Vec<_> = (0..12).map(|_| {
            let c = CheckOutput::under(root).unwrap();
            let p = c.path().to_owned();
            c.persist();
            p
        }).collect();
        // The read window takes precedence over the count limit.
        assert!(completed.iter().all(|p| p.is_dir()));
        for (i, p) in completed.iter().enumerate() {
            File::options().write(true).open(p.join(LEASE)).unwrap().set_modified(ago(2) - Duration::from_secs(i as u64)).unwrap();
        }
        let interrupted = |old: bool| {
            let CheckOutput { lease, scratch } = CheckOutput::under(root).unwrap();
            let p = scratch.persist();
            if old { lease.set_modified(ago(25)).unwrap(); age_dir(&p, ago(25)); }
            (p, lease)
        };
        let (stopped, lease) = interrupted(true); drop(lease);
        let (recent, lease) = interrupted(false); drop(lease);
        let (running, live_lease) = interrupted(true);
        let lookalike = root.join("gb-run-1-2-3");
        let unrelated = root.join("gb-run-caller");
        fs::create_dir(&lookalike).unwrap();
        fs::create_dir(&unrelated).unwrap();
        fs::write(unrelated.join(LEASE), b"A").unwrap();
        age_dir(&lookalike, ago(25));
        File::options().write(true).open(unrelated.join(LEASE)).unwrap().set_modified(ago(25)).unwrap();
        age_dir(&unrelated, ago(25));
        #[cfg(unix)] {
            let linked = root.join("gb-run-2-3-4");
            std::os::unix::fs::symlink(&stopped, linked).unwrap();
            let marker_link = root.join("gb-run-3-4-5");
            fs::create_dir(&marker_link).unwrap();
            std::os::unix::fs::symlink(unrelated.join(LEASE), marker_link.join(LEASE)).unwrap();
            age_dir(&marker_link, ago(25));
        }
        CheckOutput::under(root).unwrap().persist();
        assert!(completed[..7].iter().all(|p| p.is_dir()));
        assert!(completed[7..].iter().all(|p| !p.exists()));
        assert!(!stopped.exists());
        assert!(recent.is_dir() && running.is_dir() && lookalike.is_dir() && unrelated.is_dir());
        #[cfg(unix)] {
            assert!(root.join("gb-run-2-3-4").is_symlink());
            assert!(root.join("gb-run-3-4-5").join(LEASE).is_symlink());
        }
        drop(live_lease);
    }
}
