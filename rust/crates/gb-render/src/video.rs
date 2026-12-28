//! MP4 through ffmpeg (raw RGB frames on stdin). Needs ffmpeg on PATH or FFMPEG.
use crate::image::Image;
use anyhow::{bail, Context, Result};
use std::io::Write;
use std::process::{Child, Command, Stdio};

/// Streams frames to ffmpeg as they are rendered.
pub struct Mp4Writer { child: Child, output: Option<gb_core::file_access::Output>, waited: bool, w: usize, h: usize, frames: usize }

impl Mp4Writer {
    pub fn new(w: usize, h: usize, fps: f64, out: &std::path::Path) -> Result<Self> {
        let (w, h) = (w & !1, h & !1);
        let ffmpeg = std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
        if let Some(p) = out.parent() { if !p.as_os_str().is_empty() { gb_core::file_access::create_dir_all(p)?; } }
        let output = gb_core::file_access::Output::replace(out)?;
        let child = Command::new(&ffmpeg)
            .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-",
                   "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-crf", "20"])
            .arg(output.path())
            .stdin(Stdio::piped()).spawn().with_context(|| format!("could not start {ffmpeg} (install ffmpeg or set FFMPEG)"))?;
        Ok(Mp4Writer { child, output: Some(output), waited: false, w, h, frames: 0 })
    }
    pub fn push(&mut self, f: &Image) -> Result<()> {
        let mut buf = Vec::with_capacity(self.w * self.h * 3);
        for y in 0..self.h { for x in 0..self.w { buf.extend_from_slice(&f.get(x, y)); } }
        self.child.stdin.as_mut().unwrap().write_all(&buf)?;
        self.frames += 1;
        Ok(())
    }
    pub fn finish(mut self) -> Result<usize> {
        drop(self.child.stdin.take());
        let st = self.child.wait()?;
        self.waited = true;
        if !st.success() { bail!("ffmpeg failed ({st})"); }
        if self.frames == 0 { bail!("no frames to encode"); }
        self.output.take().unwrap().finish()?;
        Ok(self.frames)
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        if !self.waited {
            drop(self.child.stdin.take());
            // Do not release the private destination while its own encoder
            // may still be writing. Only this invocation's child is stopped.
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub fn encode_mp4(frames: &[Image], fps: f64, out: &std::path::Path) -> Result<()> {
    if frames.is_empty() { bail!("no frames to encode"); }
    let mut w = Mp4Writer::new(frames[0].w, frames[0].h, fps, out)?;
    for f in frames { w.push(f)?; }
    w.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_is_published_on_finish_not_abandonment() {
        // The production encoder is optional. If installed, use two ordinary
        // tiny frames; no alternate executable or special workload.
        let ffmpeg = std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
        if !Command::new(ffmpeg).arg("-version").stdout(Stdio::null()).stderr(Stdio::null())
            .status().is_ok_and(|s| s.success()) { return; }
        let dir = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let path = dir.path().join("clip.mp4");
        let red = Image::new(16, 16, [200, 20, 20]);
        let blue = Image::new(16, 16, [20, 20, 200]);
        encode_mp4(&[red.clone(), blue.clone()], 10., &path).unwrap();
        let old = std::fs::read(&path).unwrap();
        assert_eq!(&old[4..8], b"ftyp");
        let mut pending = Mp4Writer::new(16, 16, 10., &path).unwrap();
        pending.push(&blue).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), old);
        drop(pending);
        assert_eq!(std::fs::read(&path).unwrap(), old);
        assert!(Mp4Writer::new(16, 16, 10., &path).unwrap().finish().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), old);
        encode_mp4(&[blue, red], 10., &path).unwrap();
        let changed = std::fs::read(&path).unwrap();
        assert_eq!(&changed[4..8], b"ftyp");
        assert_ne!(changed, old);
    }
}
