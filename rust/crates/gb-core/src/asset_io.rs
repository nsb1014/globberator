//! Byte budgets for asset files. Authority is still checked by file_access;
//! pixel, solver and geometry budgets are separate from file length.
use crate::diagnostic::Diagnostic;
use serde_json::json;
use std::{fs::File, io::{self, Read, Write}, path::{Path, PathBuf}};
pub const DATA_BYTES: u64 = 64 * 1024 * 1024;
pub const GLB_BYTES: u64 = 512 * 1024 * 1024;

pub fn check_size(path: &Path, size: u64, limit: u64) -> io::Result<()> {
    if size <= limit { return Ok(()); }
    Err(size_error(path,size,limit,false))
}

fn size_error(path:&Path,size:u64,limit:u64,growing:bool)->io::Error {
    let message=if growing { format!("{}: input grew to at least {size} bytes; limit {limit}",path.display()) } else { format!("{}: {size} bytes exceeds limit {limit}",path.display()) };
    io::Error::new(io::ErrorKind::InvalidData,Diagnostic::error("asset.byteBudget",path.to_string_lossy(),"/bytes",message,Some(json!(size)),json!({"type":"integer","maximum":limit})))
}

/// When the file grows after open, consume at most one extra probe byte.
struct Limited<R> { inner: R, path: PathBuf, limit: u64, remaining: u64 }
impl<R: Read> Read for Limited<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        if self.remaining == 0 {
            return if self.inner.read(&mut [0])? == 0 { Ok(0) } else {
                Err(size_error(&self.path,self.limit.saturating_add(1),self.limit,true))
            };
        }
        let cap = self.remaining.min(buf.len() as u64) as usize;
        let n = self.inner.read(&mut buf[..cap])?;
        self.remaining -= n as u64;
        Ok(n)
    }
}

fn opened(p: &Path, limit: u64) -> io::Result<(Limited<File>, u64)> {
    let f = crate::file_access::open(p)?;
    let n = f.metadata()?.len();
    check_size(p, n, limit)?;
    Ok((Limited { inner: f, path: p.into(), limit, remaining: limit }, n))
}
pub fn reader(p: &Path, limit: u64) -> io::Result<impl Read> { Ok(opened(p, limit)?.0) }
pub fn read(p: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let (mut file, n) = opened(p, limit)?;
    let mut out = Vec::new();
    out.try_reserve_exact(n as usize).map_err(|_| io::Error::other(format!("{}: cannot allocate {n} input bytes; reduce this asset", p.display())))?;
    file.read_to_end(&mut out)?;
    Ok(out)
}
/// One inspection path accepts either a recipe or GLB by content. Choose its
/// original format from the same handle without reading a whole large recipe.
pub fn asset_or_recipe(p: &Path) -> io::Result<Vec<u8>> {
    let (mut f, n) = opened(p, GLB_BYTES)?;
    let mut head = Vec::with_capacity(4);
    f.by_ref().take(4).read_to_end(&mut head)?;
    if head != b"glTF" {
        check_size(p, n, DATA_BYTES)?;
        f.limit = DATA_BYTES;
        f.remaining = DATA_BYTES - head.len() as u64;
    }
    head.try_reserve_exact((n as usize).saturating_sub(head.len())).map_err(|_| io::Error::other(
        format!("{}: cannot allocate {n} bytes; reduce this asset",p.display())
    ))?;
    f.read_to_end(&mut head)?;
    Ok(head)
}

/// Use for streamed PNG or JSON. Never publish truncated output.
pub struct LimitedWriter<W> { inner: W, path: PathBuf, written: u64, limit: u64 }
pub fn writer<W: Write>(w: W, p: &Path, limit: u64) -> LimitedWriter<W> {
    LimitedWriter { inner: w, path: p.into(), written: 0, limit }
}
impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        check_size(&self.path, self.written.saturating_add(buf.len() as u64), self.limit)?;
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> { self.inner.flush() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probe_after_metadata_never_consumes_more_than_one_extra_byte() {
        for (data, ok) in [(b"abc".as_slice(), true), (b"abcdef".as_slice(), false)] {
            let mut r = Limited { inner: data, path: "sample.png".into(), remaining: 3, limit: 3 };
            let mut out = Vec::new();
            let result = r.read_to_end(&mut out);
            assert_eq!(result.is_ok(), ok);
            assert_eq!(out, b"abc");
            assert_eq!(data.len() - r.inner.len(), if ok { 3 } else { 4 });
            if let Err(e)=result { let d=e.get_ref().unwrap().downcast_ref::<Diagnostic>().unwrap();
                assert_eq!(e.kind(),io::ErrorKind::InvalidData);
                assert_eq!((d.code,d.path.as_str()),("asset.byteBudget","/bytes"));
                assert_eq!(d.received,Some(json!(4)));
                assert_eq!(d.allowed["maximum"],json!(3)); }
        }
    }
    #[test]
    fn matching_read_write_budget_on_opened_file() {
        let p=std::env::temp_dir().join(format!("gb-budget-test-{}",std::process::id()));
        std::fs::write(&p,b"abcd").unwrap();
        assert_eq!(read(&p,4).unwrap(),b"abcd");
        let e=read(&p,3).unwrap_err();
        let d=e.get_ref().unwrap().downcast_ref::<Diagnostic>().unwrap();
        assert_eq!(d.id,p.to_str().unwrap());
        assert_eq!(d.received,Some(json!(4)));
        assert_eq!(d.allowed["maximum"],json!(3));
        std::fs::remove_file(&p).unwrap();
        let mut v=vec![];
        let mut w=writer(&mut v,&p,3);
        w.write_all(b"abc").unwrap();
        assert!(w.write_all(b"d").is_err());
        assert_eq!(v,b"abc");
    }
}
