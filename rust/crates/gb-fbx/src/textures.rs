//! Opt-in FBX texture lookup. Names in the FBX are lookup keys, never paths.
//! The user-supplied directory is the only search root. As with file_access,
//! static links/reparse points are refused below that root; this does not
//! protect against a hostile concurrent change to the filesystem.

use crate::Limits;
use gb_core::diagnostic::Diagnostic;
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fs::{self, Metadata},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const MAX_RELATIVE_NAME: usize = 4096;
const MAX_BASENAME: usize = 1024;

/// Independent image and directory budgets, in addition to the FBX and GLB
/// limits. Callers may lower, not raise, these ceilings. Decoder workspace
/// estimates and limits are not a total process RSS guarantee.
#[derive(Debug, Clone)]
pub struct TextureLimits {
    pub max_file_bytes: usize,
    pub max_axis: usize,
    pub max_pixels: usize,
    pub max_decoded_bytes: usize,
    /// Cumulative normalized image decode work, not retained decoded memory.
    pub max_total_decoded_bytes: usize,
    pub max_total_bytes: usize,
    pub max_dir_entries: usize,
    pub max_dir_depth: usize,
    pub max_candidates: usize,
}

impl Default for TextureLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 64 * 1024 * 1024,
            max_axis: 8192,
            max_pixels: 8192 * 8192,
            max_decoded_bytes: 128 * 1024 * 1024,
            max_total_decoded_bytes: 1024 * 1024 * 1024,
            max_total_bytes: 256 * 1024 * 1024,
            max_dir_entries: 16_384,
            max_dir_depth: 32,
            max_candidates: 64,
        }
    }
}

impl TextureLimits {
    pub(crate) fn validate(&self) -> Result<()> {
        let hard = Self::default();
        for (name, value, max) in [
            ("max_file_bytes", self.max_file_bytes, hard.max_file_bytes),
            ("max_axis", self.max_axis, hard.max_axis),
            ("max_pixels", self.max_pixels, hard.max_pixels),
            ("max_decoded_bytes", self.max_decoded_bytes, hard.max_decoded_bytes),
            ("max_total_decoded_bytes", self.max_total_decoded_bytes, hard.max_total_decoded_bytes),
            ("max_total_bytes", self.max_total_bytes, hard.max_total_bytes),
            ("max_dir_entries", self.max_dir_entries, hard.max_dir_entries),
            ("max_dir_depth", self.max_dir_depth, hard.max_dir_depth),
            ("max_candidates", self.max_candidates, hard.max_candidates),
        ] {
            ensure!((1..=max).contains(&value),
                "FBX texture_limits.{name} must be between 1 and {max}");
        }
        Ok(())
    }
    pub(crate) fn report(&self) -> Value {
        json!({
            "maxFileBytes":self.max_file_bytes,"maxAxis":self.max_axis,
            "maxPixels":self.max_pixels,"maxDecodedBytes":self.max_decoded_bytes,
            "maxTotalDecodedBytes":self.max_total_decoded_bytes,
            "maxTotalBytes":self.max_total_bytes,"maxDirectoryEntries":self.max_dir_entries,
            "maxDirectoryDepth":self.max_dir_depth,"maxCandidates":self.max_candidates,
        })
    }
}

fn input_error(code:&'static str, path:&str, message:&str, received:Value, allowed:Value)->Diagnostic {
    Diagnostic::error(code,"texture",path,message,Some(received),allowed)
}
fn texture_limit(field:&str, received:usize, maximum:usize)->Diagnostic {
    input_error("fbx.textureLimit",&format!("/texture_limits/{field}"),"Texture limit exceeded",json!(received),json!({"maximum":maximum}))
}

fn basename(s: &str) -> Option<&str> {
    let leaf = s.rsplit(['/', '\\']).next()?;
    // Never turn any of these strings into a Path, even an ordinary name.
    // Avoid ambiguous drive names, controls, trailing separators and "."/"..".
    (!leaf.is_empty() && leaf != "." && leaf != ".." && leaf.len() <= MAX_BASENAME
        && !leaf.contains(':') && !leaf.chars().any(char::is_control)).then_some(leaf)
}

pub(crate) struct Reference {
    pub basename: Option<String>,
    issue: Option<&'static str>,
    alternate: Option<String>,
}

impl Reference {
    pub(crate) fn new(filename: &str, relative: &str) -> Self {
        let relative = basename(relative);
        let filename = basename(filename);
        match (relative, filename) {
            (Some(r), Some(f)) if !r.eq_ignore_ascii_case(f) => Self {
                basename: Some(r.into()), issue: Some("conflictingBasenames"), alternate: Some(f.into()),
            },
            (Some(s), _) | (_, Some(s)) => Self { basename: Some(s.into()), issue: None, alternate: None },
            _ => Self { basename: None, issue: Some("invalidBasename"), alternate: None },
        }
    }
    pub(crate) fn key(&self) -> Option<String> {
        (self.issue.is_none()).then(|| self.basename.as_ref().unwrap().to_ascii_lowercase())
    }
    pub(crate) fn missing_fields(&self, row: &mut Value, reason: &str, candidates: &[Candidate]) {
        row["basename"] = json!(self.basename);
        row["reason"] = json!(reason);
        if let Some(other) = &self.alternate {
            row["referenceBasenames"] = json!([self.basename.as_deref().unwrap(), other]);
        }
        if !candidates.is_empty() {
            row["candidates"] = json!(candidates.iter().map(|c| &c.name).collect::<Vec<_>>());
        }
    }
}

pub(crate) struct Candidate {
    relative: PathBuf,
    pub name: String,
}

pub(crate) enum Resolution<'a> {
    Found(&'a Candidate),
    Missing(&'static str, &'a [Candidate]),
}

pub(crate) fn resolve<'a>(reference: &Reference, resolver: Option<&'a Resolver>) -> Resolution<'a> {
    if let Some(issue) = reference.issue { return Resolution::Missing(issue, &[]); }
    let Some(resolver) = resolver else { return Resolution::Missing("notRequested", &[]); };
    let key = reference.key().unwrap();
    match resolver.matches.get(&key).map(Vec::as_slice).unwrap_or(&[]) {
        [] => Resolution::Missing("notFound", &[]),
        [one] => Resolution::Found(one),
        many => Resolution::Missing("ambiguous", many),
    }
}

fn plain(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Also skip junctions/mount points/other reparse entries.
        if meta.file_attributes() & 0x400 != 0 { return false; }
    }
    !meta.file_type().is_symlink()
}

fn relative_name(path: &Path) -> Result<String> {
    let names = path.components().map(|part| match part {
        Component::Normal(s) => s.to_str().context("matching texture path is not Unicode; use a folder with ordinary file names"),
        _ => bail!("invalid enumerated texture path"),
    }).collect::<Result<Vec<_>>>()?;
    Ok(names.join("/"))
}

pub(crate) struct Resolver {
    root: PathBuf,
    matches: HashMap<String, Vec<Candidate>>,
}

impl Resolver {
    pub(crate) fn new(dir: &Path, wanted: &HashSet<String>, limits: &TextureLimits) -> Result<Self> {
        // A supplied root may have its own spelling/link; authorize its actual
        // target. Do not grant any additional permission to a scoped MCP call.
        let root = gb_core::file_access::canonicalize(dir)
            .with_context(|| format!("authorize --textures directory {}", dir.display()))?;
        let mut this = Self { root, matches: HashMap::new() };
        this.checked(Path::new(""), true)?;
        if wanted.is_empty() { return Ok(this); }
        let mut stack = vec![(PathBuf::new(), 0usize)];
        let mut entries = 0usize;
        while let Some((relative, depth)) = stack.pop() {
            let here = this.checked(&relative, true)?;
            for entry in gb_core::file_access::read_dir(&here)? {
                let entry = entry?;
                entries = entries.checked_add(1).context("texture directory entry count overflow")?;
                if entries>limits.max_dir_entries {return Err(texture_limit("max_dir_entries",entries,limits.max_dir_entries).into());}
                // Metadata without following the entry itself.
                let meta = fs::symlink_metadata(entry.path())?;
                if !plain(&meta) { continue; }
                let leaf = entry.file_name();
                let child = relative.join(&leaf);
                if meta.is_dir() {
                    if depth>=limits.max_dir_depth {return Err(texture_limit("max_dir_depth",depth+1,limits.max_dir_depth).into());}
                    ensure!(child.as_os_str().len() <= MAX_RELATIVE_NAME,
                        "--textures directory path is too long; supply a narrower folder");
                    stack.push((child, depth + 1));
                } else if meta.is_file() {
                    let Some(leaf) = leaf.to_str() else { continue; };
                    let key = leaf.to_ascii_lowercase();
                    if !wanted.contains(&key) { continue; }
                    ensure!(child.as_os_str().len() <= MAX_RELATIVE_NAME,
                        "matching texture path is too long; supply a narrower folder");
                    this.checked(&child, false)?;
                    let name = relative_name(&child)?;
                    let matches = this.matches.entry(key).or_default();
                    if matches.len()>=limits.max_candidates {return Err(texture_limit("max_candidates",matches.len()+1,limits.max_candidates).into());}
                    matches.push(Candidate { relative: child, name });
                }
            }
        }
        for paths in this.matches.values_mut() { paths.sort_by(|a,b| a.name.cmp(&b.name)); }
        Ok(this)
    }

    /// Check each enumerated component without following a static link; then
    /// verify canonical containment and the application read policy. The same
    /// check runs immediately before each directory enumeration or file open.
    fn checked(&self, relative: &Path, directory: bool) -> Result<PathBuf> {
        let mut path = self.root.clone();
        let mut meta = fs::symlink_metadata(&path)?;
        ensure!(plain(&meta) && meta.is_dir(), "--textures root is not an ordinary directory");
        for part in relative.components() {
            let Component::Normal(name) = part else { bail!("invalid enumerated texture path"); };
            ensure!(meta.is_dir(), "texture path parent is not a directory");
            path.push(name);
            meta = fs::symlink_metadata(&path)?;
            ensure!(plain(&meta), "--textures link/reparse entry refused: {}", relative.display());
        }
        ensure!(if directory { meta.is_dir() } else { meta.is_file() },
            "--textures entry is not an ordinary {}", if directory {"directory"} else {"file"});
        let real = gb_core::file_access::canonicalize(&path)?;
        ensure!(real.starts_with(&self.root), "--textures entry escaped the supplied directory");
        Ok(real)
    }

    pub(crate) fn read(&self, candidate: &Candidate, limit: usize) -> Result<Vec<u8>> {
        let path = self.checked(&candidate.relative, false)?;
        let mut file = gb_core::file_access::open(&path)?;
        let meta = file.metadata()?;
        ensure!(meta.is_file(), "texture {:?} is not an ordinary file", candidate.name);
        if meta.len()>limit as u64 {
            return Err(input_error("fbx.textureEncodedLimit","--textures","Texture encoded file exceeds remaining byte budget",
                json!({"path":candidate.name,"bytes":meta.len()}),json!({"bytes":{"maximum":limit}})).into());
        }
        let mut out = BoundedBytes::new(limit);
        let mut buf = [0u8; 16384];
        loop {
            // Read one bounded chunk at a time. A growing file cannot grow
            // the allocation past its approved cap.
            let probe=(limit-out.data.len()+1).min(buf.len());
            let n = file.read(&mut buf[..probe])?;
            if n == 0 { break; }
            out.write_all(&buf[..n]).with_context(|| format!("read texture {:?}; texture_limits.max_file_bytes/max_total_bytes budget exceeded", candidate.name))?;
        }
        Ok(out.data)
    }
}

/// Explicit Vec capacity bound, also used for the streaming TGA→PNG encoder.
struct BoundedBytes {
    data: Vec<u8>,
    limit: usize,
}
impl BoundedBytes {
    fn new(limit: usize) -> Self { Self { data: Vec::new(), limit } }
}
impl Write for BoundedBytes {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let need = self.data.len().checked_add(bytes.len()).ok_or_else(|| io::Error::other("texture byte count overflow"))?;
        if need > self.limit { return Err(io::Error::other("texture byte budget exceeded")); }
        if need > self.data.capacity() {
            let cap = need.max(self.data.capacity().saturating_mul(2)).min(self.limit);
            self.data.try_reserve_exact(cap - self.data.len()).map_err(|_| io::Error::other("cannot allocate bounded texture buffer"))?;
        }
        self.data.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

/// Input bytes (including a source TGA) and bytes embedded in GLB are
/// separately charged. The full GLB builder independently caps all output.
pub(crate) struct Budget<'a> {
    limits: &'a TextureLimits,
    total: usize,
    memory: usize,
    total_decoded: usize,
    input: usize,
    output: usize,
    decoded: usize,
}
impl<'a> Budget<'a> {
    pub(crate) fn new(limits: &'a Limits) -> Self {
        let total = limits.texture_limits.max_total_bytes.min(limits.max_output_bytes);
        let total_decoded = limits.texture_limits.max_total_decoded_bytes
            .min(limits.max_memory_bytes.saturating_mul(2)).min(limits.max_output_bytes.saturating_mul(2));
        Self { limits: &limits.texture_limits, total, memory: limits.max_memory_bytes,
            total_decoded, input: 0, output: 0, decoded: 0 }
    }
    pub(crate) fn input_limit(&self) -> usize {
        self.limits.max_file_bytes.min(self.total - self.input).min(self.memory)
    }
    fn output_limit(&self) -> usize {
        self.limits.max_file_bytes.min(self.total - self.output)
    }
    pub(crate) fn report(&self) -> Value {
        json!({
            "encodedInputBytes":self.input,"emittedImageBytes":self.output,
            "decodedBytesCharged":self.decoded,
            "effectiveTotalEncodedBytes":self.total,"effectiveTotalDecodedBytes":self.total_decoded,
        })
    }
    pub(crate) fn account_input(&mut self, bytes: usize) -> Result<()> {
        if bytes>self.input_limit() {
            return Err(input_error("fbx.textureEncodedLimit","--textures","Texture encoded input exceeds remaining byte budget",
                json!({"bytes":bytes}),json!({"bytes":{"maximum":self.input_limit()}})).into());
        }
        self.input += bytes;
        Ok(())
    }
    pub(crate) fn account_output(&mut self, bytes: usize) -> Result<()> {
        ensure!(bytes <= self.output_limit(),
            "texture encoded output {bytes} bytes exceeds remaining per-file/total texture output budget of {} bytes (texture_limits.max_file_bytes/max_total_bytes)", self.output_limit());
        self.output += bytes;
        Ok(())
    }
    fn dimensions(&self, w: usize, h: usize) -> Result<usize> {
        if !(w>0 && h>0 && w<=self.limits.max_axis && h<=self.limits.max_axis) {
            return Err(input_error("fbx.textureDimensions","/texture_limits/max_axis","Texture dimension outside supported range",
                json!([w,h]),json!({"items":{"minimum":1,"maximum":self.limits.max_axis}})).into());
        }
        let pixels = w.checked_mul(h).context("texture pixel count overflow")?;
        if pixels>self.limits.max_pixels {return Err(texture_limit("max_pixels",pixels,self.limits.max_pixels).into());}
        Ok(pixels)
    }
    fn decoded(&mut self, pixels: usize, channels: usize) -> Result<usize> {
        let bytes = pixels.checked_mul(channels).context("texture decoded byte count overflow")?;
        if bytes>self.limits.max_decoded_bytes || bytes>self.memory {
            return Err(texture_limit("max_decoded_bytes",bytes,self.limits.max_decoded_bytes.min(self.memory)).into());
        }
        let total = self.decoded.checked_add(bytes).context("aggregate decoded texture bytes overflow")?;
        if total>self.total_decoded {return Err(texture_limit("max_total_decoded_bytes",total,self.total_decoded).into());}
        self.decoded = total;
        Ok(bytes)
    }
    fn workspace(&self, input: usize, decoded: usize, scratch: usize) -> Result<usize> {
        let used = input.checked_add(decoded).and_then(|n| n.checked_add(scratch)).context("texture decode workspace overflow")?;
        ensure!(used <= self.memory,
            "texture decoding needs a conservative {used} bytes, exceeding max_memory_bytes ({}); reduce the image dimensions", self.memory);
        Ok(self.memory - used)
    }
}

#[derive(Debug)]
pub(crate) struct Image<'a> {
    pub bytes: Cow<'a, [u8]>,
    pub mime: &'static str,
    pub source_format: &'static str,
    pub width: usize,
    pub height: usize,
    /// Alpha channel in the actual validated image (including expanded PNG tRNS).
    pub has_alpha: bool,
}

fn zeroed(bytes: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.try_reserve_exact(bytes).context("allocate bounded decoded texture")?;
    out.resize(bytes, 0);
    Ok(out)
}

pub(crate) fn image<'a>(bytes: &'a [u8], name: Option<&str>, budget: &mut Budget<'_>) -> Result<Option<Image<'a>>> {
    ensure!(!bytes.is_empty(), "selected texture file is empty");
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ensure!(bytes.len() <= budget.output_limit(), "texture PNG exceeds remaining texture output byte budget");
        let (width, height, has_alpha) = validate_png(bytes, budget)?;
        Ok(Some(Image { bytes: Cow::Borrowed(bytes), mime: "image/png", source_format: "png", width, height, has_alpha }))
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        ensure!(bytes.len() <= budget.output_limit(), "texture JPEG exceeds remaining texture output byte budget");
        let (width, height) = validate_jpeg(bytes, budget)?;
        Ok(Some(Image { bytes: Cow::Borrowed(bytes), mime: "image/jpeg", source_format: "jpeg", width, height, has_alpha: false }))
    } else if name.and_then(|s| s.rsplit_once('.')).is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("tga")) {
        Ok(Some(tga_png(bytes, budget)?))
    } else {
        if name.and_then(|s| s.rsplit_once('.')).is_some_and(|(_, ext)|
            ["png","jpg","jpeg"].iter().any(|known| ext.eq_ignore_ascii_case(known))) {
            bail!("texture filename indicates PNG or JPEG but image signature is invalid");
        }
        Ok(None)
    }
}

fn validate_png(bytes: &[u8], budget: &mut Budget<'_>) -> Result<(usize, usize, bool)> {
    // Same normalized still-frame layout as the existing renderer. The
    // header and pixel limits precede allocation of the output canvas; cap
    // decoder-controlled allocations as well.
    let internal = (budget.workspace(bytes.len(), 0, 0)? / 2).min(64 * 1024 * 1024);
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_limits(png::Limits { bytes: internal });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let info = decoder.read_header_info().context("invalid texture PNG header")?;
    let (w,h) = (info.width as usize, info.height as usize);
    let pixels = budget.dimensions(w,h)?;
    let mut reader = decoder.read_info().context("invalid texture PNG metadata")?;
    ensure!(reader.info().animation_control.is_none(), "animated PNG texture is unsupported; supply a still PNG");
    let (color, depth) = reader.output_color_type();
    ensure!(depth == png::BitDepth::Eight && color != png::ColorType::Indexed, "unsupported decoded PNG texture layout");
    let size = budget.decoded(pixels, color.samples())?;
    budget.workspace(bytes.len(), size, internal)?;
    ensure!(reader.output_buffer_size() == size, "unexpected texture PNG canvas size");
    let mut out = zeroed(size)?;
    let frame = reader.next_frame(&mut out).context("invalid texture PNG frame")?;
    ensure!(frame.width as usize == w && frame.height as usize == h && frame.buffer_size() == size
        && frame.color_type == color && frame.bit_depth == depth, "unexpected texture PNG first-frame layout");
    reader.finish().context("invalid texture PNG ending")?;
    let has_alpha = matches!(color, png::ColorType::GrayscaleAlpha | png::ColorType::Rgba);
    Ok((w,h,has_alpha))
}

fn validate_jpeg(bytes: &[u8], budget: &mut Budget<'_>) -> Result<(usize, usize)> {
    use jpeg_decoder::{CodingProcess, PixelFormat};
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    decoder.read_info().context("invalid texture JPEG header")?;
    let info = decoder.info().context("texture JPEG has no image info")?;
    let (w,h) = (usize::from(info.width),usize::from(info.height));
    let pixels = budget.dimensions(w,h)?;
    let stride = match info.pixel_format {
        PixelFormat::RGB24 => 3,
        PixelFormat::L8 => 1,
        other => bail!("unsupported JPEG texture pixel format {other:?}; use RGB or 8-bit grayscale"),
    };
    let progressive = info.coding_process == CodingProcess::DctProgressive;
    ensure!(!progressive || pixels <= 4096 * 4096,
        "progressive JPEG texture exceeds 4096 x 4096 pixel budget");
    let size = budget.decoded(pixels, stride)?;
    // Coefficient/sample buffers may cover padded MCUs, not just the final
    // frame; charge a conservative extra workspace before decode. As in the
    // renderer, this is not a total process-memory claim.
    let padded_w = w.div_ceil(32) * 32;
    let padded_h = h.div_ceil(32) * 32;
    let scratch = padded_w.checked_mul(padded_h).and_then(|n| n.checked_mul(if progressive {16} else {8}))
        .context("JPEG texture workspace overflow")?;
    budget.workspace(bytes.len(), size, scratch)?;
    decoder.set_max_decoding_buffer_size(size);
    let out = decoder.decode().context("invalid texture JPEG data")?;
    ensure!(out.len() == size, "texture JPEG decoded layout differs from header");
    Ok((w,h))
}

fn take_tga<'a>(bytes:&'a [u8], pos:&mut usize, stride:usize) -> Result<&'a [u8]> {
    let p=*pos;
    let end=p.checked_add(stride).context("TGA texture byte offset overflow")?;
    let src=bytes.get(p..end).context("truncated TGA texture pixels")?;
    *pos=end;
    Ok(src)
}

fn tga_png<'a>(bytes: &[u8], budget: &mut Budget<'_>) -> Result<Image<'a>> {
    ensure!(bytes.len() >= 18, "truncated TGA texture header");
    let kind = bytes[2];
    let bits = bytes[16];
    let desc = bytes[17];
    let rle = matches!(kind,10|11);
    let stride = match (bytes[1],kind,bits) {
        (0,2|10,24) => 3,
        (0,2|10,32) => 4,
        (0,3|11,8) => 1,
        _ => bail!("unsupported TGA texture type {kind} / {bits} bits; use uncompressed or RLE 24/32-bit truecolor or 8-bit grayscale TGA, or convert to PNG"),
    };
    ensure!(desc & 0xc0 == 0 && (desc & 0x0f == 0 || stride == 4 && desc & 0x0f == 8),
        "unsupported TGA texture interleaving/attribute bits; convert to PNG");
    let w = u16::from_le_bytes([bytes[12],bytes[13]]) as usize;
    let h = u16::from_le_bytes([bytes[14],bytes[15]]) as usize;
    let pixels = budget.dimensions(w,h)?;
    let size = budget.decoded(pixels,stride)?;
    // Streaming PNG encoder plus bounded row/filter/deflate workspace.
    let remaining_memory = budget.workspace(bytes.len(),size,8 * 1024 * 1024)?;
    let output_limit = budget.output_limit().min(remaining_memory);
    ensure!(output_limit > 0, "no remaining byte budget to encode TGA texture as PNG");
    let mut pos = 18 + bytes[0] as usize;
    ensure!(pos <= bytes.len(), "truncated TGA texture image ID");
    if !rle && bytes.len()-pos<size {
        return Err(input_error("fbx.tgaTruncated","/texture/tga/pixels","TGA pixel data shorter than its declared size",
            json!(bytes.len()-pos),json!({"minimum":size})).into());
    }
    let mut out = zeroed(size)?;
    let mut put = |i: usize, src: &[u8]| {
        let (mut row,mut col) = (i/w,i%w);
        if desc & 0x20 == 0 { row=h-1-row; }
        if desc & 0x10 != 0 { col=w-1-col; }
        let to = (row*w+col)*stride;
        if stride == 1 { out[to]=src[0]; }
        else {
            out[to..to+3].copy_from_slice(&[src[2],src[1],src[0]]);
            if stride == 4 {
                // With no declared alpha attributes the fourth byte is
                // undefined, not transparency. Preserve declared 8-bit alpha.
                out[to+3]=if desc & 0x0f == 8 {src[3]}else{255};
            }
        }
    };
    let mut i = 0usize;
    while i < pixels {
        let (count,repeated) = if rle {
            let head = *bytes.get(pos).context("truncated TGA texture RLE packet")?;
            pos += 1;
            ((head as usize & 127)+1,head & 128 != 0)
        } else { (pixels-i,false) };
        if count>pixels-i {
            return Err(input_error("fbx.tgaPacketCount","/texture/tga/rle","TGA RLE packet exceeds remaining image pixels",
                json!(count),json!({"maximum":pixels-i})).into());
        }
        if repeated {
            let p=take_tga(bytes,&mut pos,stride)?;
            for k in i..i+count { put(k,p); }
        } else {
            for k in i..i+count { put(k,take_tga(bytes,&mut pos,stride)?); }
        }
        i += count;
    }
    let mut encoded = BoundedBytes::new(output_limit);
    let mut encoder = png::Encoder::new(&mut encoded,w as u32,h as u32);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_color(match stride {1=>png::ColorType::Grayscale,3=>png::ColorType::Rgb,_=>png::ColorType::Rgba});
    let mut writer=encoder.write_header().context("encode TGA texture PNG header")?;
    {
        let mut stream=writer.stream_writer_with_size(32 * 1024).context("encode TGA texture PNG stream")?;
        stream.write_all(&out).context("encode TGA texture PNG pixels within output byte budget")?;
        stream.finish().context("finish TGA texture PNG stream")?;
    }
    writer.finish().context("finish TGA texture PNG")?;
    Ok(Image { bytes:Cow::Owned(encoded.data),mime:"image/png",source_format:"tga",width:w,height:h,
        has_alpha:stride==4 && desc & 0x0f == 8 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(kind: u8, bits: u8, desc: u8) -> Vec<u8> {
        let mut v=vec![0;18];
        v[2]=kind;v[12]=2;v[14]=2;v[16]=bits;v[17]=desc;
        v
    }

    #[test]
    fn tga_rle_preserves_bgr_alpha_and_both_origin_axes() {
        let mut input=header(10,32,0x18); // right-bottom origin, 8-bit alpha
        input.extend_from_slice(&[0x81,1,2,3,4,0x01,5,6,7,8,9,10,11,12]);
        let limits=Limits::default(); let mut b=Budget::new(&limits);
        let image=tga_png(&input,&mut b).unwrap();
        assert!(image.has_alpha);
        let mut reader=png::Decoder::new(image.bytes.as_ref()).read_info().unwrap();
        let mut got=vec![0;reader.output_buffer_size()];
        reader.next_frame(&mut got).unwrap();
        assert_eq!(got,[11,10,9,12,7,6,5,8,3,2,1,4,3,2,1,4]);
    }

    #[test]
    fn tga_raw_rgb_and_rle_gray_preserve_the_drawn_pixels() {
        let limits=Limits::default(); let mut b=Budget::new(&limits);
        let mut rgb=header(2,24,0x20);
        rgb.extend_from_slice(&[3,2,1,6,5,4,9,8,7,12,11,10]);
        let mut gray=header(11,8,0x20);
        gray.extend_from_slice(&[0x81,14,0x01,26,31]);
        for (source,want) in [(&rgb,vec![1u8,2,3,4,5,6,7,8,9,10,11,12]),(&gray,vec![14u8,14,26,31])] {
            let image=tga_png(source,&mut b).unwrap();
            assert!(!image.has_alpha);
            let mut reader=png::Decoder::new(image.bytes.as_ref()).read_info().unwrap();
            let mut got=vec![0;reader.output_buffer_size()];
            reader.next_frame(&mut got).unwrap();
            assert_eq!(got,want);
        }
    }

    #[test]
    fn tga_bad_packet_and_dimensions_refused_before_growth() {
        let limits=Limits::default(); let mut b=Budget::new(&limits);
        let mut v=header(10,24,0x20);
        v.extend_from_slice(&[0x84,0,0,0]);
        let e=tga_png(&v,&mut b).unwrap_err();
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("fbx.tgaPacketCount","/texture/tga/rle"));
        assert_eq!(d.received,Some(json!(5)));
        assert_eq!(d.allowed["maximum"],4);
        let mut short=header(2,24,0);
        short.extend_from_slice(&[1,2,3]);
        let e=tga_png(&short,&mut b).unwrap_err();
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("fbx.tgaTruncated","/texture/tga/pixels"));
        assert_eq!(d.received,Some(json!(3)));
        assert_eq!(d.allowed["minimum"],12);
        let lower = Limits { texture_limits:TextureLimits { max_axis:1,..Default::default() },..Default::default() };
        let e=tga_png(&v,&mut Budget::new(&lower)).unwrap_err();
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("fbx.textureDimensions","/texture_limits/max_axis"));
        assert_eq!(d.received,Some(json!([2,2])));
        assert_eq!(d.allowed["items"]["maximum"],1);
    }

    #[test]
    fn aggregate_decode_work_is_charged_before_another_image() {
        let limits=Limits { texture_limits:TextureLimits {max_total_decoded_bytes:20,..Default::default()},..Default::default() };
        let mut budget=Budget::new(&limits);
        assert_eq!(budget.decoded(4,4).unwrap(),16);
        let e=budget.decoded(4,4).unwrap_err();
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("fbx.textureLimit","/texture_limits/max_total_decoded_bytes"));
        assert_eq!(d.received,Some(json!(32)));
        assert_eq!(d.allowed["maximum"],20);
        assert_eq!(budget.decoded(1,4).unwrap(),4);
    }

    #[test]
    fn missing_texture_report_contains_only_observed_fields() {
        let reference=Reference::new("a.png","b.png");
        let mut row=json!({});
        reference.missing_fields(&mut row,"conflictingBasenames",&[]);
        assert_eq!(row,json!({"basename":"b.png","reason":"conflictingBasenames","referenceBasenames":["b.png","a.png"]}));
        let reference=Reference::new("paint.png","paint.png");
        let candidates=[
            Candidate {relative:PathBuf::from("first/paint.png"),name:"first/paint.png".into()},
            Candidate {relative:PathBuf::from("second/paint.png"),name:"second/paint.png".into()},
        ];
        let mut row=json!({});
        reference.missing_fields(&mut row,"ambiguous",&candidates);
        assert_eq!(row,json!({"basename":"paint.png","reason":"ambiguous","candidates":["first/paint.png","second/paint.png"]}));
    }

    #[test]
    fn source_names_are_never_paths_and_output_is_bounded() {
        let r=Reference::new(r"C:\outside\A.TGA", "../a.tga");
        assert_eq!(r.key().as_deref(),Some("a.tga"));
        assert!(Reference::new("/outside/a.png","../b.png").key().is_none());
        assert!(Reference::new("../..","").key().is_none());
        let mut sink=BoundedBytes::new(4);
        sink.write_all(b"abc").unwrap();
        assert!(sink.write_all(b"xy").is_err());
        assert_eq!(sink.data,b"abc");
    }
}
