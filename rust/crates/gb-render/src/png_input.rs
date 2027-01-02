//! Normalize one PNG frame to 8-bit samples without changing color space or
//! compositing alpha. Callers apply their own limits and pixel interpretation.
use anyhow::{ensure, Context, Result};
use gb_core::diagnostic::Diagnostic;
use serde_json::json;
use png::{BitDepth, ColorType};
use std::io::Read;

#[derive(Default)]
pub struct PngLimits {
    pub max_pixels: Option<usize>,
    /// Bytes in the normalized native layout (gray, gray+alpha, RGB or RGBA).
    pub max_decoded_bytes: Option<usize>,
    pub expected_size: Option<[usize; 2]>,
    pub still_only: bool,
}

pub struct DecodedPng {
    pub size: [usize; 2],
    color: ColorType,
    data: Vec<u8>,
}

fn layout(w: usize, h: usize, channels: usize) -> Result<(usize, usize)> {
    ensure!(w > 0 && h > 0, "PNG dimensions must be nonzero");
    let pixels = w.checked_mul(h).context("PNG pixel count overflow")?;
    let bytes = pixels.checked_mul(channels).context("PNG byte count overflow")?;
    ensure!(bytes <= isize::MAX as usize, "PNG buffer exceeds addressable size");
    Ok((pixels, bytes))
}

impl DecodedPng {
    pub fn read(input: impl Read, limits: PngLimits) -> Result<Self> {
        let mut decoder = png::Decoder::new(input);
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        // The pixel budget only needs IHDR. Refuse it before reading image
        // data, ancillary chunks or allocating the normalized frame.
        if let Some(limit)=limits.max_pixels {
            let info=decoder.read_header_info().map_err(|e|Diagnostic::error("image.pngHeader","PNG","/image/header","Invalid PNG header",Some(json!({"decoderError":e.to_string()})),json!({"format":"PNG"})))?;
            let (w,h)=(info.width as usize,info.height as usize);
            let pixels=w.checked_mul(h).with_context(||format!("PNG {w}x{h} pixel count overflow; limit is {limit} pixels; reduce the image dimensions"))?;
            if pixels>limit {
                return Err(Diagnostic::error("image.pngPixelBudget","PNG","/image/dimensions","PNG pixel budget exceeded",
                    Some(json!({"width":w,"height":h,"pixels":pixels})),json!({"pixels":{"maximum":limit}})).into());
            }
        }
        let mut reader = decoder.read_info().map_err(|e|Diagnostic::error("image.pngHeader","PNG","/image/header","Invalid PNG header",Some(json!({"decoderError":e.to_string()})),json!({"format":"PNG"})))?;
        let meta = reader.info();
        let canvas = [meta.width as usize, meta.height as usize];
        let (color, depth) = reader.output_color_type();
        ensure!(depth == BitDepth::Eight && color != ColorType::Indexed, "unsupported decoded PNG format");
        let channels = color.samples();
        let (_, bytes) = layout(canvas[0], canvas[1], channels)?;
        if let Some(limit) = limits.max_decoded_bytes {
            if bytes>limit {return Err(Diagnostic::error("image.pngByteBudget","PNG","/image/decodedBytes","Decoded PNG byte budget exceeded",Some(json!(bytes)),json!({"maximum":limit})).into());}
        }
        if let Some(expected) = limits.expected_size {
            if canvas!=expected {return Err(Diagnostic::error("image.pngDimensions","PNG","/image/dimensions","PNG dimensions differ from expected size",Some(json!(canvas)),json!({"const":expected})).into());}
        }
        if limits.still_only {
            if let Some(control)=meta.animation_control {
                return Err(Diagnostic::error("image.pngAnimated","PNG","/image/animation","Animated PNG is unsupported by this consumer",Some(json!({"frames":control.num_frames})),json!({"animated":false})).into());
            }
        }
        ensure!(reader.output_buffer_size() == bytes, "unexpected decoded PNG canvas layout");
        let mut data = Vec::new();
        data.try_reserve_exact(bytes).context("cannot allocate PNG buffer")?;
        data.resize(bytes, 0);
        let frame = reader.next_frame(&mut data).context("invalid PNG frame")?;
        let size = [frame.width as usize, frame.height as usize];
        // Only consume the PNG's default image: even for an animated PNG
        // its IDAT image occupies the full IHDR canvas (never a later frame).
        ensure!(size == canvas && frame.bit_depth == depth && frame.color_type == color &&
                frame.line_size == size[0] * channels && frame.buffer_size() == bytes,
                "unexpected decoded PNG first-frame layout");
        Ok(Self { size, color, data })
    }

    pub fn has_alpha(&self) -> bool {
        matches!(self.color, ColorType::GrayscaleAlpha | ColorType::Rgba)
    }

    pub fn pixels(&self) -> impl ExactSizeIterator<Item = [u8; 4]> + '_ {
        self.data.chunks_exact(self.color.samples()).map(|p| match p {
            [g] => [*g, *g, *g, 255],
            [g, a] => [*g, *g, *g, *a],
            [r, g, b] => [*r, *g, *b, 255],
            [r, g, b, a] => [*r, *g, *b, *a],
            _ => unreachable!("validated 8-bit pixel layout"),
        })
    }

    pub fn into_rgba(self) -> Result<(usize, usize, Vec<u8>)> {
        let [w, h] = self.size;
        if self.color == ColorType::Rgba {
            return Ok((w, h, self.data));
        }
        let (_, bytes) = layout(w, h, 4)?;
        let mut out = Vec::new();
        out.try_reserve_exact(bytes).context("cannot allocate PNG RGBA buffer")?;
        for pixel in self.pixels() { out.extend_from_slice(&pixel); }
        Ok((w, h, out))
    }
}
