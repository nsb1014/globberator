//! Deferred CPU rasterizer: G-buffer by row bands in parallel, then shading
//! with hemisphere + sun light, PCF sun shadows, ground shadow and grid.
use crate::image::{lin_to_srgb_fast, srgb_to_lin, Image};
use crate::view::Camera;
use gb_core::{math::*,diagnostic::Diagnostic};
use serde_json::json;
use rayon::prelude::*;
use std::sync::Arc;

// The exporter accepts --texture 8192. Keep that supported native review
// resolution, even though drawn stills and sheets have their own pixel limit.
const MAX_TEXTURE_PIXELS:usize=8192*8192;

struct TextureMap<T> { w: usize, h: usize, data: Vec<T> }

/// glTF sampler wrapping. Repeat's exact integer seam starts the next tile.
fn wrap_uv(x: f64, mode: u32) -> f64 {
    match mode {
        33071 => x, // texel() clamps; keep the native path unchanged
        33648 => { let y = x.rem_euclid(2.0); if y > 1.0 { 2.0 - y } else { y } }
        _ => x.rem_euclid(1.0),
    }
}

impl<T: Copy> TextureMap<T> {
    fn from_png(bytes: &[u8], convert: impl Fn(&[u8]) -> T) -> anyhow::Result<Self> {
        Self::from_png_limited(bytes,MAX_TEXTURE_PIXELS,convert)
    }
    fn from_png_limited(bytes: &[u8], limit: usize, convert: impl Fn(&[u8]) -> T) -> anyhow::Result<Self> {
        let image=crate::png_input::DecodedPng::read(bytes,crate::png_input::PngLimits {
            max_pixels:Some(limit),..Default::default()
        })?;
        let (w,h,rgba)=image.into_rgba()?;
        Ok(Self { w, h, data: rgba.chunks_exact(4).map(convert).collect() })
    }
    fn from_image(bytes: &[u8], mime: Option<&str>, convert: impl Fn(&[u8]) -> T) -> anyhow::Result<Self> {
        Self::from_image_limited(bytes,mime,MAX_TEXTURE_PIXELS,convert)
    }
    fn from_image_limited(bytes: &[u8], mime: Option<&str>, limit:usize, convert: impl Fn(&[u8]) -> T) -> anyhow::Result<Self> {
        use anyhow::{Context, ensure};
        let jpeg = bytes.starts_with(&[0xff, 0xd8]);
        let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
        match mime {
            Some("image/png") if !png => return Err(Diagnostic::error("image.mimeSignature","PNG","/image/signature","Image MIME and signature differ",
                Some(json!({"mime":"image/png","signature":bytes.get(..8)})),json!({"signature":[137,80,78,71,13,10,26,10]})).into()),
            Some("image/jpeg") if !jpeg => return Err(Diagnostic::error("image.mimeSignature","JPEG","/image/signature","Image MIME and signature differ",
                Some(json!({"mime":"image/jpeg","signature":bytes.get(..2)})),json!({"signature":[255,216]})).into()),
            Some("image/png"|"image/jpeg") => (),
            Some(other) => return Err(Diagnostic::error("image.unsupportedMime","mimeType","/image/mimeType","Unsupported image MIME",Some(json!(other)),json!({"enum":["image/png","image/jpeg"]})).into()),
            None if !(jpeg||png) => return Err(Diagnostic::error("image.signature","image","/image/signature","Unsupported image signature",
                Some(json!(bytes.get(..8))),json!({"formats":["PNG","JPEG"]})).into()),
            None => (),
        }
        if !jpeg { return Self::from_png_limited(bytes,limit,convert).context("PNG decode"); }
        let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
        // read_info stops before the first scan. The decoder's output-size
        // limit alone does not bound progressive coefficient allocations.
        decoder.read_info().map_err(|e| Diagnostic::error("image.jpegHeader","JPEG","/image/header",format!("Invalid JPEG header: {e}"),Some(json!({"bytes":bytes.len()})),json!({"format":"JPEG"})))?;
        let info = decoder.info().context("JPEG header has no image info")?;
        let (w, h) = (usize::from(info.width), usize::from(info.height));
        if !(w>0 && h>0 && w<=8192 && h<=8192) {return Err(Diagnostic::error("image.jpegDimensions","JPEG","/image/dimensions","JPEG dimensions outside supported range",
            Some(json!([w,h])),json!({"items":{"minimum":1,"maximum":8192}})).into());}
        let pixels = w * h;
        if pixels>limit {return Err(Diagnostic::error("image.jpegPixelBudget","JPEG","/image/dimensions","JPEG pixel budget exceeded",Some(json!({"width":w,"height":h,"pixels":pixels})),json!({"pixels":{"maximum":limit}})).into());}
        if info.coding_process == jpeg_decoder::CodingProcess::DctProgressive {
            // Progressive scans retain i16 coefficients for every component.
            // Use a smaller pixel limit; this is not a total-memory guarantee.
            if pixels>4096*4096 {return Err(Diagnostic::error("image.jpegProgressiveBudget","JPEG","/image/dimensions","Progressive JPEG pixel budget exceeded",Some(json!({"width":w,"height":h,"pixels":pixels})),json!({"pixels":{"maximum":4096*4096}})).into());}
        }
        use jpeg_decoder::PixelFormat;
        let stride = match info.pixel_format {
            PixelFormat::RGB24 => 3, PixelFormat::L8 => 1,
            other => return Err(Diagnostic::error("image.jpegPixelFormat","JPEG","/image/pixelFormat","Unsupported JPEG pixel format",Some(json!(format!("{other:?}"))),json!({"enum":["RGB24","L8"]})).into()),
        };
        decoder.set_max_decoding_buffer_size(pixels * stride);
        let raw = decoder.decode().context("JPEG decode")?;
        ensure!(raw.len() == pixels * stride, "JPEG decoded pixel count differs from header");
        let data = raw.chunks_exact(stride).map(|p| {
            let rgb = if stride == 1 { [p[0];3] } else { [p[0],p[1],p[2]] };
            convert(&rgb)
        }).collect();
        Ok(Self { w, h, data })
    }
    fn wrapped(&self, u: f64, v: f64, wrap: [u32;2]) -> T { self.texel(wrap_uv(u,wrap[0]),wrap_uv(v,wrap[1])) }
    fn texel(&self, u: f64, v: f64) -> T {
        let x = ((u.clamp(0.0, 1.0) * self.w as f64) as usize).min(self.w - 1);
        let y = ((v.clamp(0.0, 1.0) * self.h as f64) as usize).min(self.h - 1);
        self.data[y * self.w + x]
    }
}

pub struct Textures { base: TextureMap<[f32; 3]>, alpha: Option<TextureMap<u8>>, emissive: Option<TextureMap<[f32;3]>>, emissive_wrap: [u32;2], normal: Option<TextureMap<[f32; 3]>>, occlusion: Option<TextureMap<f32>>, metallic_roughness: Option<TextureMap<[u8;2]>>, mr_wrap:[u32;2], modulate_vertices: bool, wrap: [[u32;2];3] }

impl Textures {
    pub fn from_png(base: &[u8], normal: Option<&[u8]>, orm: Option<&[u8]>) -> anyhow::Result<Self> {
        use anyhow::Context;
        let base = TextureMap::from_png(base, |p| [srgb_to_lin(p[0]), srgb_to_lin(p[1]), srgb_to_lin(p[2])]).context("base color PNG")?;
        let normal = normal.map(|n| TextureMap::from_png(n, |p| [p[0] as f32 / 127.5 - 1.0, p[1] as f32 / 127.5 - 1.0, p[2] as f32 / 127.5 - 1.0])).transpose().context("normal PNG")?;
        let occlusion = orm.map(|o| TextureMap::from_png(o, |p| p[0] as f32 / 255.0)).transpose().context("occlusion PNG")?;
        Ok(Textures { base, alpha:None, emissive:None, emissive_wrap:[10497;2], normal, occlusion, metallic_roughness:None, mr_wrap:[33071;2], modulate_vertices: false, wrap: [[33071;2];3] })
    }
    pub(crate) fn from_images(base: (&[u8], Option<&str>), normal: Option<(&[u8], Option<&str>)>, orm: Option<(&[u8], Option<&str>)>) -> anyhow::Result<Self> {
        use anyhow::Context;
        let base = TextureMap::from_image(base.0, base.1, |p| [srgb_to_lin(p[0]), srgb_to_lin(p[1]), srgb_to_lin(p[2])]).context("base color image")?;
        let normal = normal.map(|(n,m)| TextureMap::from_image(n,m, |p| [p[0] as f32 / 127.5 - 1.0, p[1] as f32 / 127.5 - 1.0, p[2] as f32 / 127.5 - 1.0])).transpose().context("normal image")?;
        let occlusion = orm.map(|(o,m)| TextureMap::from_image(o,m, |p| p[0] as f32 / 255.0)).transpose().context("occlusion image")?;
        Ok(Textures { base, alpha:None, emissive:None, emissive_wrap:[10497;2], normal, occlusion, metallic_roughness:None, mr_wrap:[33071;2], modulate_vertices: false, wrap: [[33071;2];3] })
    }
    // Additional maps exist only on imported materials that actually use them.
    pub(crate) fn without_base() -> Self {
        Self { base:TextureMap { w:1,h:1,data:vec![[1.;3]] }, alpha:None, emissive:None, emissive_wrap:[10497;2], normal:None, occlusion:None, metallic_roughness:None, mr_wrap:[10497;2], modulate_vertices:true, wrap:[[10497;2];3] }
    }
    // Retained imported-only appearance maps are charged separately in the
    // scene's texture cache; no extra per-sample or per-band buffers.
    pub(crate) fn appearance_bytes(&self)->usize {
        self.metallic_roughness.as_ref().map_or(0,|m|m.data.len()*2)+
            self.alpha.as_ref().map_or(0,|m|m.data.len())+
            self.emissive.as_ref().map_or(0,|m|m.data.len()*size_of::<[f32;3]>())
    }
    pub(crate) fn with_alpha_image(mut self, bytes: &[u8], mime: Option<&str>) -> anyhow::Result<Self> {
        self.alpha=Some(TextureMap::from_image(bytes,mime,|p|p.get(3).copied().unwrap_or(255))?);
        Ok(self)
    }
    pub(crate) fn with_emissive_image(mut self, bytes: &[u8], mime: Option<&str>, wrap:[u32;2]) -> anyhow::Result<Self> {
        self.emissive=Some(TextureMap::from_image_limited(bytes,mime,MAX_TEXTURE_PIXELS.min(gb_gltf::MAX_DECODED_BYTES/size_of::<[f32;3]>()),|p|[srgb_to_lin(p[0]),srgb_to_lin(p[1]),srgb_to_lin(p[2])])?);
        self.emissive_wrap=wrap;
        Ok(self)
    }
    pub(crate) fn with_metallic_roughness(mut self, bytes:&[u8], mime:Option<&str>, wrap:[u32;2])->anyhow::Result<Self>{
        // glTF G and B are linear roughness and metallic, not sRGB.
        self.metallic_roughness=Some(TextureMap::from_image_limited(bytes,mime,MAX_TEXTURE_PIXELS.min(gb_gltf::MAX_DECODED_BYTES/2),|p|[p[1],p[2]])?);
        self.mr_wrap=wrap;
        Ok(self)
    }
    pub(crate) fn with_wrap(mut self, wrap: [[u32;2];3]) -> Self { self.wrap = wrap; self }
    /// External glTF base color is texture × linear vertex/material RGB.
    pub(crate) fn with_vertex_modulation(mut self) -> Self { self.modulate_vertices = true; self }
    /// Native exported textures have always supplied the whole base color.
    /// Tint them once at decode time, without changing their vertex treatment
    /// or adding a branch to the pixel shader for normal native output.
    pub(crate) fn with_base_factor(mut self, factor: [f32; 3]) -> Self {
        for rgb in &mut self.base.data {
            for k in 0..3 { rgb[k] *= factor[k]; }
        }
        self
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub enum AlphaMode { #[default] Opaque, Mask(f32), Blend }

#[derive(Clone, Default)]
pub struct RenderMesh {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    /// Linear RGB per vertex.
    pub colors: Vec<f32>,
    pub indices: Vec<u32>,
    pub uvs: Option<Vec<f32>>,
    pub tangents: Option<Vec<f32>>,
    pub textures: Option<Arc<Textures>>,
    /// Optional glTF roughness, metallic factors. None retains plain clay shading.
    pub pbr: Option<[f32;2]>,
    /// Rest-vertex recipe roughness; overrides the uniform roughness factor.
    pub vertex_roughness: Option<Vec<f32>>,
    /// 0..1 per vertex: replaces colour with a heat ramp.
    pub heat: Option<Vec<f32>>,
    pub alpha_mode: AlphaMode,
    pub alpha_factor: f32,
    pub vertex_alpha: Option<Vec<f32>>,
    pub emissive_factor: [f32;3],
    pub double_sided: bool,
}

impl RenderMesh {
    // The rasterizer is bounded: Blend uses ordered coverage, not a sorted
    // list of fragments. Every sample keeps at most its existing nearest hit.
    fn covered(&self, layer:u32, t:&[u32], w:[f64;3], x:usize, y:usize) -> bool {
        if matches!(self.alpha_mode, AlphaMode::Opaque) { return true; }
        let at=|a:&[f32], stride:usize, k:usize| { let q=|i:usize|a[stride*t[i] as usize+k] as f64; q(2)+w[0]*(q(0)-q(2))+w[1]*(q(1)-q(2)) };
        let mut alpha=self.alpha_factor as f64;
        if let Some(a)=&self.vertex_alpha { alpha*=at(a,1,0); }
        if let (Some(uv),Some(tex))=(&self.uvs,&self.textures) {
            if let Some(a)=&tex.alpha { alpha*=a.wrapped(at(uv,2,0),at(uv,2,1),tex.wrap[0]) as f64/255.; }
        }
        match self.alpha_mode {
            AlphaMode::Opaque=>true,
            AlphaMode::Mask(c)=>alpha>=c as f64,
            AlphaMode::Blend=>{
                const B:[[u8;4];4]=[[0,8,2,10],[12,4,14,6],[3,11,1,9],[15,7,13,5]];
                // Each triangle shifts the thresholds, so layers hide each
                // other's gaps instead of all leaving the same samples open.
                let shift=layer.wrapping_mul(0x9E37_79B1)>>28;
                alpha>(((B[y%4][x%4] as u32+shift)%16) as f64+0.5)/16.
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Options { pub width: usize, pub height: usize, pub supersample: usize, pub ground: bool, pub grid: f64, pub shadows: bool, pub wire: bool }
impl Default for Options { fn default() -> Self { Options { width: 1200, height: 800, supersample: 2, ground: true, grid: 0.1, shadows: true, wire: false } } }

const BG: [f32; 3] = [0.6939, 0.6724, 0.6308]; // 0xd9d6d0 in linear
// Fixed preview environment: GGX microfacet distribution, Schlick Fresnel
// and masking, with a simple reflected hemisphere instead of an HDR probe.
// This is an inexpensive material preview, not a path-traced lighting match.
fn shade_pbr(albedo:V3,n:V3,view:V3,h:V3,hemi:V3,ndl:f64,lit:f64,occ:f64,roughness:f64,metallic:f64)->V3 {
    let r=roughness.clamp(0.0,1.0);
    let metallic=metallic.clamp(0.0,1.0);
    let nv=dot(n,view).max(1e-5);
    let nh=dot(n,h).max(0.0);
    let vh=dot(view,h).clamp(0.0,1.0);
    // A finite highlight width approximates the non-point studio light.
    let a2=r.max(0.15).powi(4);
    let d=nh*nh*(a2-1.0)+1.0;
    let distribution=a2/(std::f64::consts::PI*d*d);
    let k=(r+1.0).powi(2)/8.0;
    let vis=|x:f64| 1.0/(x*(1.0-k)+k);
    let spec=distribution*vis(nv)*vis(ndl)*0.25;
    let f=(1.0-vh).powi(5);
    // Brian Karis, "Physically Based Shading on Mobile" (Epic, 2014),
    // environment BRDF analytic fit adapted from Dimitar Lazarov:
    // https://www.unrealengine.com/blog/physically-based-shading-on-mobile
    // Fit the roughness/view-dependent integrated specular response instead
    // of applying pointwise Fresnel to the entire reflected hemisphere.
    let r0=1.0-r;
    let a004=(r0*r0).min((-9.28*nv).exp2())*r0+0.0425-0.0275*r;
    let env_a=1.04-0.572*r-1.04*a004;
    let env_b=-0.04+0.022*r+1.04*a004;
    let reflection=sub(scale(n,2.0*nv),view);
    let reflected=lerp3(GROUND_LIGHT, SKY,0.5*reflection[1]+0.5);
    let env=lerp3(reflected,hemi,r);
    [0,1,2].map(|c|{
        let f0=0.04*(1.0-metallic)+albedo[c]*metallic;
        let fresnel=f0+(1.0-f0)*f;
        let diffuse=albedo[c]*(1.0-metallic);
        let direct=(diffuse*(1.0-fresnel)*std::f64::consts::FRAC_1_PI+fresnel*spec)*ndl*lit*2.2;
        let ambient=diffuse*(1.0-f0)*hemi[c]*1.6*occ*std::f64::consts::FRAC_1_PI;
        let reflect=(f0*env_a+env_b).max(0.0);
        direct+ambient+reflect*env[c]*0.45*occ
    })
}

// Set the fixed studio exposure so a white diffuse surface stays below
// display white even under the key light. Reserve the upper display range
// for specular highlights; the continuous shoulder rolls those off instead
// of clipping them, without compressing the ordinary diffuse range.
fn preview_shoulder(x:f32)->f32 {
    let x=x*0.82;
    if x<=0.9 {x} else {let y=x-0.9;0.9+0.1*y/(y+0.1)}
}

const SKY: V3 = [1.0, 1.0, 1.0];
const GROUND_LIGHT: V3 = [0.2542, 0.2307, 0.1845]; // 0x8a8478 linear

pub fn heat_ramp(t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    let stops = [[0.05, 0.05, 0.35], [0.0, 0.45, 0.9], [0.1, 0.8, 0.3], [0.95, 0.85, 0.1], [0.9, 0.1, 0.05]];
    let x = t * 4.0;
    let i = (x as usize).min(3);
    let f = x - i as f32;
    let (a, b) = (stops[i], stops[i + 1]);
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

impl Drop for ShadowMap { fn drop(&mut self) { let d = std::mem::take(&mut self.depth); SDEPTH.with(|c| *c.borrow_mut() = d); } }

struct ShadowMap { res: usize, origin: V3, right: V3, up: V3, fwd: V3, half: f64, depth: Vec<f32>, occupied: [i64; 4] }

impl ShadowMap {
    fn build(meshes: &[RenderMesh], light: V3, res: usize) -> Self {
        let fwd = scale(light, -1.0);
        let right = norm(cross(fwd, [0.0, 1.0, 0.0]));
        let up = cross(right, fwd);
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for m in meshes { for p in m.positions.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(p[k] as f64); hi[k] = hi[k].max(p[k] as f64); } } }
        let center = lerp3(lo, hi, 0.5);
        let half = len(sub(hi, lo)) * 0.5 * 1.05 + 1e-6;
        let origin = sub(center, scale(fwd, half * 2.0));
        let mut sm = ShadowMap { res, origin, right, up, fwd, half, depth: vec![], occupied: [0; 4] };
        let proj: Vec<Vec<[f64; 3]>> = meshes.iter().map(|m| m.positions.chunks_exact(3).map(|p| sm.project([p[0] as f64, p[1] as f64, p[2] as f64])).collect()).collect();
        // Store only the texel rectangle the meshes cover: outside it every tap is lit.
        let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for q in proj.iter().flatten() {
            x0 = x0.min(q[0].floor() as i64); x1 = x1.max(q[0].ceil() as i64);
            y0 = y0.min(q[1].floor() as i64); y1 = y1.max(q[1].ceil() as i64);
        }
        let (x0, y0) = (x0.clamp(0, res as i64), y0.clamp(0, res as i64));
        let (x1, y1) = ((x1 + 1).clamp(x0, res as i64), (y1 + 1).clamp(y0, res as i64));
        let (rw, rh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        sm.occupied = [x0, y0, rw as i64, rh as i64];
        let (fx, fy) = (x0 as f64, y0 as f64);
        let band = 32;
        let nb = rh.div_ceil(band).max(1);
        let mut bins: Vec<Vec<(u32, u32)>> = vec![vec![]; nb];
        for (mi, m) in meshes.iter().enumerate() {
            for (ti, t) in m.indices.chunks_exact(3).enumerate() {
                let (a, b, c) = (proj[mi][t[0] as usize], proj[mi][t[1] as usize], proj[mi][t[2] as usize]);
                if !m.double_sided && signed_area(a, b, c) >= 0.0 { continue; }
                let (lo, hi) = (a[1].min(b[1]).min(c[1]) - fy, a[1].max(b[1]).max(c[1]) - fy);
                if hi < 0.0 || lo > rh as f64 { continue; }
                let b0 = (lo.max(0.0) as usize / band).min(nb - 1);
                let b1 = (hi.max(0.0) as usize / band).min(nb - 1);
                for bin in &mut bins[b0..=b1] { bin.push((mi as u32, ti as u32)); }
            }
        }
        let mut depth = SDEPTH.with(|c| std::mem::take(&mut *c.borrow_mut()));
        depth.clear();
        depth.resize(rw * rh, f32::INFINITY);
        if rw > 0 {
            depth.par_chunks_mut(rw * band).enumerate().for_each(|(bi, rows)| {
                let (r0, r1) = (bi * band, ((bi + 1) * band).min(rh));
                for &(mi, ti) in &bins[bi] {
                    let t = &meshes[mi as usize].indices[3 * ti as usize..3 * ti as usize + 3];
                    let pr = &proj[mi as usize];
                    let sh = |q: [f64; 3]| [q[0] - fx, q[1] - fy, q[2]];
                    let (a, b, c) = (sh(pr[t[0] as usize]), sh(pr[t[1] as usize]), sh(pr[t[2] as usize]));
                    raster_tri(a, b, c, rw, rh, r0, r1, |x, y, w| {
                        let z = (w[0] * a[2] + w[1] * b[2] + w[2] * c[2]) as f32;
                        let i = (y - r0) * rw + x;
                        if z < rows[i] && meshes[mi as usize].covered(ti ^ ((mi as u32)<<20),t,w,x+x0 as usize,y+y0 as usize) { rows[i] = z; }
                    });
                }
            });
        }
        sm.depth = depth;
        sm
    }
    fn project(&self, p: V3) -> [f64; 3] {
        let d = sub(p, self.origin);
        let s = self.res as f64 / (2.0 * self.half);
        [(dot(d, self.right) + self.half) * s, (self.half - dot(d, self.up)) * s, dot(d, self.fwd)]
    }
    /// 1 = lit, 0 = shadowed (3x3 PCF). `occupied` = [x0, y0, width, height] of the stored texels.
    fn lit(&self, p: V3, bias: f64) -> f64 {
        let q = self.project(p);
        let (cx, cy) = (q[0].floor() as i64, q[1].floor() as i64);
        let [x0, y0, rw, rh] = self.occupied;
        if cx + 1 < x0 || cx - 1 >= x0 + rw || cy + 1 < y0 || cy - 1 >= y0 + rh { return 1.0; }
        let mut lit = 0.0;
        for dy in -1..=1 { for dx in -1..=1 {
            let (x, y) = (cx + dx - x0, cy + dy - y0);
            if x < 0 || y < 0 || x >= rw || y >= rh { lit += 1.0; continue; }
            if q[2] - bias <= self.depth[(y * rw + x) as usize] as f64 { lit += 1.0; }
        } }
        lit / 9.0
    }
}

/// Edge-function rasterizer over pixel centres in rows [y0, y1); calls f(x, y, screen barycentrics).
/// Background sample: colour without shadow, and the ground point (NaN = no ground).
#[derive(Clone, Copy)]
struct Bg { c: [f32; 3], g: [f32; 3] }

const CACHED_SAMPLES: usize = 4_194_304;
const DRAW_TARGET: usize = 1 << 30;
const SHADOW_BYTES: usize = 2048 * 2048 * size_of::<f32>();

fn cached_background(samples: usize) -> bool { samples <= CACHED_SAMPLES }

/// Exact same sample function in the small shared cache and in the large drawing loop.
#[allow(clippy::too_many_arguments)]
fn background_sample(x: usize, y: usize, cam: &Camera, w: usize, h: usize, aspect: f64, tanh: f64, fwd: V3, right: V3, up: V3, opts: &Options) -> Bg {
    let sx = ((x as f64 + 0.5) / w as f64 * 2.0 - 1.0) * tanh * aspect;
    let sy = (1.0 - (y as f64 + 0.5) / h as f64 * 2.0) * tanh;
    let dir = norm(add(add(fwd, scale(right, sx)), scale(up, sy)));
    let mut c = BG;
    let mut g = [f32::NAN; 3];
    if opts.ground && dir[1] < -1e-6 {
        let t = -cam.eye[1] / dir[1];
        let gp = add(cam.eye, scale(dir, t));
        if gp[0].abs() <= 2.0 && gp[2].abs() <= 2.0 && t < cam.far {
            if opts.grid > 0.0 {
                let px_world = t * 2.0 * tanh / h as f64 * 1.2;
                let line = |v: f64| { let m = (v / opts.grid).round() * opts.grid; (v - m).abs() < px_world * 0.6 };
                if line(gp[0]) || line(gp[2]) {
                    let center = gp[0].abs() < px_world || gp[2].abs() < px_world;
                    let gc = if center { 0.3185 } else { 0.4969 };
                    for k in 0..3 { c[k] = c[k] * 0.65 + gc * 0.35; }
                }
            }
            g = gp.map(|v| v as f32);
        }
    }
    Bg { c, g }
}

fn background(cam: &Camera, w: usize, h: usize, opts: &Options, sample: impl Fn(usize,usize) -> Bg + Sync) -> Option<Arc<Vec<Bg>>> {
    static CACHE: std::sync::Mutex<Option<(Vec<u64>, Arc<Vec<Bg>>)>> = std::sync::Mutex::new(None);
    if !cached_background(w * h) {
        CACHE.lock().unwrap().take();
        return None;
    }
    let key: Vec<u64> = [cam.eye[0], cam.eye[1], cam.eye[2], cam.target[0], cam.target[1], cam.target[2], cam.fov_deg, cam.far, opts.grid, w as f64, h as f64, opts.ground as u8 as f64]
        .iter().map(|v| v.to_bits()).collect();
    if let Some((k,v)) = &*CACHE.lock().unwrap() { if *k == key { return Some(v.clone()); } }
    let px = Arc::new((0..w*h).into_par_iter().map(|i| sample(i % w, i / w)).collect());
    *CACHE.lock().unwrap() = Some((key, Arc::clone(&px)));
    Some(px)
}

/// Twice the screen-space area (y down): negative for front faces (CCW in the world).
/// Meshes are closed, so culling back faces changes no pixel (checked on clay and LODs).
#[inline]
fn signed_area(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 { (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) }

fn raster_tri(a: [f64; 3], b: [f64; 3], c: [f64; 3], w: usize, h: usize, y0: usize, y1: usize, mut f: impl FnMut(usize, usize, [f64; 3])) {
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if area.abs() < 1e-12 { return; }
    let minx = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
    let maxx = (a[0].max(b[0]).max(c[0]).ceil().max(0.0) as usize).min(w);
    let miny = (a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize).max(y0);
    let maxy = (a[1].max(b[1]).max(c[1]).ceil().max(0.0) as usize).min(h).min(y1);
    if minx >= maxx || miny >= maxy { return; }
    // Edge functions as planes in (px, py), pre-divided by the area.
    let inv = 1.0 / area;
    // w0 = ((b-p) x (c-p)) / area, w1 = ((c-p) x (a-p)) / area
    let (e0x, e0y, e0c) = ((b[1] - c[1]) * inv, (c[0] - b[0]) * inv, (b[0] * c[1] - b[1] * c[0]) * inv);
    let (e1x, e1y, e1c) = ((c[1] - a[1]) * inv, (a[0] - c[0]) * inv, (c[0] * a[1] - c[1] * a[0]) * inv);
    for y in miny..maxy {
        let py = y as f64 + 0.5;
        let px0 = minx as f64 + 0.5;
        let mut w0 = e0x * px0 + e0y * py + e0c;
        let mut w1 = e1x * px0 + e1y * py + e1c;
        for x in minx..maxx {
            let w2 = 1.0 - w0 - w1;
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 { f(x, y, [w0, w1, w2]); }
            w0 += e0x;
            w1 += e1x;
        }
    }
}

#[derive(Clone, Copy)]
struct GPix { depth: f32, mesh: u16, tri: u32, b: [f32; 2] }
impl GPix { #[inline] fn bary(&self) -> [f32; 3] { [self.b[0], self.b[1], 1.0 - self.b[0] - self.b[1]] } }

thread_local! {
    static GBUF: std::cell::RefCell<Vec<GPix>> = const { std::cell::RefCell::new(Vec::new()) };
    static SDEPTH: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
    static SHADE: std::cell::RefCell<Vec<[f32; 3]>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Working-set target, not a scene-size limit. Include retained output pixels,
/// shadow map and cache (including a camera change); input geometry is not a raster budget.
fn rgb_bytes(opts: &Options) -> usize {
    opts.width.saturating_mul(opts.height).saturating_mul(3)
}
fn frame_bytes(opts: &Options) -> usize {
    rgb_bytes(opts).saturating_add(if opts.shadows { SHADOW_BYTES } else { 0 })
}
fn fixed_bytes(opts: &Options) -> usize {
    let pixels = opts.width.saturating_mul(opts.height);
    let ss = opts.supersample.max(1);
    let samples = pixels.saturating_mul(ss).saturating_mul(ss);
    frame_bytes(opts)
        .saturating_add(if cached_background(samples) { 2 * samples * size_of::<Bg>() } else { 0 })
}

fn one_row(opts: &Options) -> usize {
    let ss = opts.supersample.max(1);
    opts.width.saturating_mul(ss).saturating_mul(ss)
        .saturating_mul(size_of::<GPix>() + size_of::<[f32;3]>()).max(1)
}

/// Rows per band (normally 16), maximum simultaneously live band buffers.
fn band_plan(opts: &Options, available: usize) -> (usize,usize) {
    let row = one_row(opts);
    let rows = (available / row).clamp(1,16);
    (rows, (available / row.saturating_mul(rows)).max(1))
}

/// A fixed-camera video may keep a single private backdrop whenever it and two
/// frames (including normal band scratch and encoder copies) fit the target.
fn video_plan(opts: &Options) -> (bool, usize) {
    let ss = opts.supersample.max(1);
    let shared_bytes = opts.width.saturating_mul(opts.height).saturating_mul(ss).saturating_mul(ss)
        .saturating_mul(size_of::<Bg>());
    let frame = frame_bytes(opts).saturating_add(one_row(opts).saturating_mul(16))
        .saturating_add(rgb_bytes(opts));
    let share = shared_bytes.saturating_add(frame.saturating_mul(2)) <= DRAW_TARGET;
    let left = DRAW_TARGET - if share { shared_bytes } else { 0 };
    (share, (left / frame.max(1)).clamp(1,16))
}

/// One fixed-camera view's immutable backdrop is counted once and released
/// with that video or clip strip. It never touches the still-image cache.
pub struct FixedCameraRaster { cam: Camera, opts: Options, shared: Option<Vec<Bg>>, batch: usize, target: usize }

impl FixedCameraRaster {
    pub fn new(cam: &Camera, opts: &Options) -> Self {
        let (share, batch) = video_plan(opts);
        Self::with_backdrop(cam,opts,share,batch,DRAW_TARGET)
    }
    /// Ordinary/too-large pictures follow the existing still route. Reserve
    /// final sheet tiles and one RGB encoder copy before sharing a backdrop.
    pub fn for_strip(opts: &Options, camera: impl FnOnce() -> anyhow::Result<Camera>) -> anyhow::Result<Option<Self>> {
        if !strip_can_share(opts) { return Ok(None); }
        Ok(Some(Self::with_backdrop(&camera()?,opts,true,1,SHEET_DRAW_TARGET)))
    }
    fn with_backdrop(cam: &Camera, opts: &Options, share: bool, batch: usize, target: usize) -> Self {
        let shared = share.then(|| {
            let ss = opts.supersample.max(1);
            let (w,h) = (opts.width * ss, opts.height * ss);
            let v = View::new(cam, opts, None);
            (0..w*h).into_par_iter().map(|i| background_sample(i % w, i / w, cam, w, h, v.aspect, 1.0 / v.f, v.fwd, v.right, v.up, opts)).collect()
        });
        Self { cam: *cam, opts: opts.clone(), shared, batch, target }
    }
    pub fn camera(&self) -> &Camera { &self.cam }
    pub fn batch_size(&self) -> usize { self.batch }
    pub fn frame(&self, meshes: &[RenderMesh], together: usize) -> Image {
        let kept = self.shared.as_ref().map_or(0, |bg| bg.len() * size_of::<Bg>());
        let target = ((self.target - kept) / together.max(1)).saturating_sub(rgb_bytes(&self.opts));
        render_projection(meshes, &self.cam, &self.opts, None, target, Backdrop::Video(self.shared.as_deref()))
    }
}

enum Backdrop<'a> { Still, Video(Option<&'a [Bg]>) }

struct View { aspect: f64, f: f64, fwd: V3, right: V3, up: V3 }
impl View {
    fn new(cam: &Camera, opts: &Options, ortho: Option<f64>) -> Self {
        Self::oriented(cam,opts,ortho,None)
    }
    fn oriented(cam:&Camera,opts:&Options,ortho:Option<f64>,vertical:Option<V3>)->Self{
        let fwd = norm(sub(cam.target, cam.eye));
        let vertical = vertical.unwrap_or_else(|| if ortho.is_some() && fwd[1].abs() > 1.0 - 1e-12 { [0., 0., -1.] } else { [0., 1., 0.] });
        let right = norm(cross(fwd, vertical));
        Self { aspect: opts.width as f64 / opts.height as f64, fwd, right, up: cross(right, fwd),
            f: ortho.map_or_else(|| 1.0 / (cam.fov_deg.to_radians() / 2.0).tan(), |height| 2.0 / height) }
    }
}

// Callers may be accumulating a sheet while drawing; all its retained RGB tiles
// together fit the final checked sheet size. Budget conservatively even for a single view.
const SHEET_DRAW_TARGET: usize = DRAW_TARGET - 3 * crate::picture_size::MAX_PIXELS;

fn strip_can_share(opts: &Options) -> bool {
    let ss = opts.supersample.max(1);
    let samples = opts.width.saturating_mul(opts.height).saturating_mul(ss).saturating_mul(ss);
    !cached_background(samples) && samples.saturating_mul(size_of::<Bg>())
        .saturating_add(frame_bytes(opts)).saturating_add(rgb_bytes(opts))
        .saturating_add(one_row(opts).saturating_mul(16)) <= SHEET_DRAW_TARGET
}

pub fn render(meshes: &[RenderMesh], cam: &Camera, opts: &Options) -> Image {
    render_projection(meshes, cam, opts, None, SHEET_DRAW_TARGET, Backdrop::Still)
}

/// Parallel rays over a vertical extent in scene units. The ground grid is
/// perspective-only. From directly above, screen up is -Z and right is +X.
pub fn render_orthographic(meshes: &[RenderMesh], cam: &Camera, opts: &Options, height: f64) -> Image {
    render_projection(meshes, cam, &Options { ground: false, ..opts.clone() }, Some(height), SHEET_DRAW_TARGET, Backdrop::Still)
}

// Test-only trigger, captured on the caller thread and used in the actual
// parallel drawing band. No production option, environment or feature.
#[cfg(test)]
thread_local! { static FAIL_DRAW_BAND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Draw a diagnostic using literal per-face colors. The ordinary raster path
/// still uses its original shading/culling, statically dispatched below.
pub fn render_face_colors(meshes: &[RenderMesh], cam: &Camera, opts: &Options,
    face_colors: &[Vec<[u8; 3]>]) -> anyhow::Result<Image> {
    render_face_colors_oriented(meshes,cam,opts,face_colors,None)
}

/// Diagnostic-only camera roll: the camera's vertical direction can follow
/// the same actual rotating joint as its eye/target. Ordinary camera and
/// material paths retain their original vertical direction.
pub fn render_face_colors_with_up(meshes:&[RenderMesh],cam:&Camera,opts:&Options,
    face_colors:&[Vec<[u8;3]>],up:V3)->anyhow::Result<Image>{
    anyhow::ensure!(up.iter().all(|v|v.is_finite())&&len(up)>1e-12&&
        len(cross(norm(sub(cam.target,cam.eye)),norm(up)))>1e-9,
        "joint-relative camera vertical direction is undefined");
    render_face_colors_oriented(meshes,cam,opts,face_colors,Some(up))
}
fn render_face_colors_oriented(meshes:&[RenderMesh],cam:&Camera,opts:&Options,
    face_colors:&[Vec<[u8;3]>],vertical:Option<V3>)->anyhow::Result<Image>{
    crate::picture_size::raster(opts.width,opts.height,opts.supersample.max(1))?;
    anyhow::ensure!(meshes.len() == face_colors.len() && meshes.len() < u16::MAX as usize,
        "diagnostic face colors do not match rendered meshes");
    for (m,c) in meshes.iter().zip(face_colors) {
        anyhow::ensure!(m.indices.len() % 3 == 0 && m.indices.len()/3 == c.len(),
            "diagnostic face colors do not match rendered triangle indices");
        anyhow::ensure!(m.positions.len()%3==0 && m.indices.iter().all(|&v| (v as usize)<m.positions.len()/3),
            "diagnostic mesh has an invalid triangle index");
    }
    let linear: Vec<Vec<[f32;3]>> = face_colors.iter().map(|r|r.iter()
        .map(|&c| c.map(srgb_to_lin)).collect()).collect();
    Ok(render_projection_impl::<true>(meshes, cam,
        &Options { shadows:false, wire:false, ground:false, ..opts.clone() },
        None, SHEET_DRAW_TARGET, Backdrop::Still, &linear,vertical))
}

fn render_projection(meshes: &[RenderMesh], cam: &Camera, opts: &Options, ortho: Option<f64>, target: usize, backdrop: Backdrop) -> Image {
    render_projection_impl::<false>(meshes,cam,opts,ortho,target,backdrop,&[],None)
}

fn render_projection_impl<const DIAGNOSTIC:bool>(meshes: &[RenderMesh], cam: &Camera, opts: &Options,
    ortho: Option<f64>, target: usize, backdrop: Backdrop, face_colors: &[Vec<[f32;3]>],vertical:Option<V3>) -> Image {
    let ss = opts.supersample.max(1);
    let (w, h) = (opts.width * ss, opts.height * ss);
    let View { aspect, f, fwd, right, up } = View::oriented(cam, opts, ortho,vertical);
    // Screen coords + clip w per vertex.
    let screen: Vec<Vec<[f64; 3]>> = meshes.iter().map(|m| m.positions.chunks_exact(3).map(|p| {
        let d = sub([p[0] as f64, p[1] as f64, p[2] as f64], cam.eye);
        let z = dot(d, fwd);
        let divisor = if ortho.is_some() { 1.0 } else { z };
        let x = dot(d, right) * f / aspect / divisor;
        let y = dot(d, up) * f / divisor;
        [(x * 0.5 + 0.5) * w as f64, (0.5 - y * 0.5) * h as f64, z]
    }).collect()).collect();
    let fixed = if matches!(backdrop, Backdrop::Still) { fixed_bytes(opts) } else { frame_bytes(opts) };
    let (output_rows, max_workers) = band_plan(opts, target.saturating_sub(fixed));
    let band = output_rows * ss;
    let nb = h.div_ceil(band);
    // Bin triangles to row bands once (in mesh, triangle order: depth ties stay deterministic).
    let mut bins: Vec<Vec<(u32, u32)>> = vec![vec![]; nb];
    for (mi, m) in meshes.iter().enumerate() {
        let sc = &screen[mi];
        for (ti, t) in m.indices.chunks_exact(3).enumerate() {
            let (a, b, c) = (sc[t[0] as usize], sc[t[1] as usize], sc[t[2] as usize]);
            if a[2] < cam.near || b[2] < cam.near || c[2] < cam.near { continue; }
            if !DIAGNOSTIC && !m.double_sided && signed_area(a, b, c) >= 0.0 { continue; }
            let (lo, hi) = (a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1]));
            if hi < 0.0 || lo > h as f64 { continue; }
            if a[0].max(b[0]).max(c[0]) < 0.0 || a[0].min(b[0]).min(c[0]) > w as f64 { continue; }
            let b0 = (lo.max(0.0) as usize / band).min(nb - 1);
            let b1 = (hi.max(0.0) as usize / band).min(nb - 1);
            for bin in &mut bins[b0..=b1] { bin.push((mi as u32, ti as u32)); }
        }
    }
    // Shadow map first; then each row band is rasterized, shaded and resolved
    // while its buffers are in cache (no full-frame G-buffer).
    let light = norm([2.5, 4.0, 3.0]);
    let shadow = if opts.shadows { Some(ShadowMap::build(meshes, light, 2048)) } else { None };
    let bias = shadow.as_ref().map_or(0.0, |s| 2.0 * s.half * 2.5 / s.res as f64);
    let tanh = 1.0 / f;
    let sample = |x,y| background_sample(x, y, cam, w, h, aspect, tanh, fwd, right, up, opts);
    let still = if matches!(backdrop, Backdrop::Still) { background(cam, w, h, opts, &sample) } else { None };
    let bgs: Option<&[Bg]> = match backdrop { Backdrop::Still => still.as_ref().map(|b| &b[..]), Backdrop::Video(b) => b };
    let shade_mesh = |p: GPix| -> [f32; 3] {
        if DIAGNOSTIC { return face_colors[p.mesh as usize][p.tri as usize]; }
        let m = &meshes[p.mesh as usize];
        let t = &m.indices[3 * p.tri as usize..3 * p.tri as usize + 3];
        let bw = p.bary().map(|v| v as f64);
        let at = |arr: &[f32], s: usize, k: usize| bw[0] * arr[s * t[0] as usize + k] as f64 + bw[1] * arr[s * t[1] as usize + k] as f64 + bw[2] * arr[s * t[2] as usize + k] as f64;
        let pos = [at(&m.positions, 3, 0), at(&m.positions, 3, 1), at(&m.positions, 3, 2)];
        let mut n = norm([at(&m.normals, 3, 0), at(&m.normals, 3, 1), at(&m.normals, 3, 2)]);
        let mut albedo = if m.colors.is_empty() { [0.26; 3] } else { [at(&m.colors, 3, 0), at(&m.colors, 3, 1), at(&m.colors, 3, 2)] };
        let mut occ = 1.0;
        let mut pbr = m.vertex_roughness.as_ref().map(|r| [at(r,1,0),0.0]).or_else(||m.pbr.map(|v|v.map(f64::from)));
        if let (Some(uv), Some(tex)) = (&m.uvs, &m.textures) {
            let (u, v) = (at(uv, 2, 0), at(uv, 2, 1));
            let base = tex.base.wrapped(u, v, tex.wrap[0]).map(|c| c as f64);
            albedo = if tex.modulate_vertices { [0,1,2].map(|k| base[k] * albedo[k]) } else { base };
            if let Some(o) = &tex.occlusion { occ = o.wrapped(u, v, tex.wrap[2]) as f64; }
            if let (Some(factors),Some(map))=(&mut pbr,&tex.metallic_roughness) {
                let rm=map.wrapped(u,v,tex.mr_wrap);
                for k in 0..2 { factors[k]*=f64::from(rm[k])/255.0; }
            }
            if let (Some(nm), Some(tg)) = (&tex.normal, &m.tangents) {
                let tn = nm.wrapped(u, v, tex.wrap[1]);
                let t0 = [at(tg, 4, 0), at(tg, 4, 1), at(tg, 4, 2)];
                let tt = norm(sub(t0, scale(n, dot(t0, n))));
                let bt = scale(cross(n, tt), tg[4 * t[0] as usize + 3] as f64);
                n = norm(add(add(scale(tt, tn[0] as f64), scale(bt, tn[1] as f64)), scale(n, tn[2] as f64)));
            }
        }
        if let Some(hv) = &m.heat { albedo = heat_ramp((bw[0] * hv[t[0] as usize] as f64 + bw[1] * hv[t[1] as usize] as f64 + bw[2] * hv[t[2] as usize] as f64) as f32).map(|c| c as f64); }
        // Face the camera (closed meshes; guards interpolated normals at silhouettes).
        let view = if ortho.is_some() { scale(fwd, -1.) } else { norm(sub(cam.eye, pos)) };
        if dot(n, view) < 0.0 {
            n = if m.double_sided { scale(n,-1.) } else { norm(add(n, scale(view, -1.2 * dot(n, view)))) };
        }
        let hemi = lerp3(GROUND_LIGHT, SKY, 0.5 * n[1] + 0.5);
        let lit = shadow.as_ref().map_or(1.0, |s| s.lit(add(pos, scale(n, bias)), bias));
        let ndl = dot(n, light).max(0.0);
        let hv = norm(add(light, view));
        let material = pbr.filter(|_|m.heat.is_none());
        let mut out = if let Some([roughness,metallic])=material {
            shade_pbr(albedo,n,view,hv,hemi,ndl,lit,occ,roughness,metallic).map(|v|v as f32)
        } else {
            let spec = 0.04 * { let x = dot(n, hv).max(0.0); let x3 = x * x * x; let x6 = x3 * x3; x6 * x6 } * ndl * lit * 2.2;
            let k = std::f64::consts::FRAC_1_PI;
            [0, 1, 2].map(|c| (albedo[c] * (hemi[c] * 1.6 * occ + 2.2 * ndl * lit) * k + spec) as f32)
        };
        if m.emissive_factor != [0.;3] {
            let mut emission=m.emissive_factor;
            if let (Some(uv),Some(tex))=(&m.uvs,&m.textures) {
                if let Some(map)=&tex.emissive {
                    let rgb=map.wrapped(at(uv,2,0),at(uv,2,1),tex.emissive_wrap);
                    for k in 0..3 { emission[k]*=rgb[k]; }
                }
            }
            for k in 0..3 { out[k]+=emission[k]; }
        }
        if material.is_some() { out=out.map(preview_shoulder); }
        if opts.wire && p.bary().iter().cloned().fold(1.0f32, f32::min) < 0.04 { out = out.map(|v| v * 0.35); }
        out
    };
    let shade_background = |bgp: Bg| {
        let mut c = bgp.c;
        if let (Some(s), false) = (&shadow, bgp.g[0].is_nan()) {
            let gp = bgp.g.map(|v| v as f64);
            let l = s.lit(add(gp, [0.0, bias, 0.0]), bias);
            for k in 0..3 { c[k] *= (1.0 - 0.18 * (1.0 - l)) as f32; }
        }
        c
    };
    let empty = GPix { depth: f32::INFINITY, mesh: u16::MAX, tri: 0, b: [0.0; 2] };
    let (ow, oh) = (opts.width, opts.height);
    let inv = 1.0 / (ss * ss) as f32;
    let mut px = vec![[0u8; 3]; ow * oh];
    #[cfg(test)]
    let fail_draw_band = FAIL_DRAW_BAND.with(|flag| flag.replace(false));
    let draw = |bi: usize, out: &mut [[u8;3]], g: &mut Vec<GPix>, lin: &mut Vec<[f32;3]>| {
        #[cfg(test)]
        if fail_draw_band && bi == 0 { panic!("test unwind in a worker drawing band"); }
        let (y0, y1) = (bi * band, ((bi + 1) * band).min(h));
        let rows_n = y1 - y0;
        g.clear();
        g.resize(w * rows_n, empty);
        for &(mi, ti) in &bins[bi] {
            let (m, sc) = (&meshes[mi as usize], &screen[mi as usize]);
            let t = &m.indices[3 * ti as usize..3 * ti as usize + 3];
            let (a, b, c) = (sc[t[0] as usize], sc[t[1] as usize], sc[t[2] as usize]);
            raster_tri(a, b, c, w, h, y0, y1, |x, y, s| {
                let (z, weights) = if ortho.is_some() {
                    (s[0]*a[2] + s[1]*b[2] + s[2]*c[2], [s[0], s[1]])
                } else {
                    // Perspective-correct barycentrics.
                    let (p0, p1, p2) = (s[0] / a[2], s[1] / b[2], s[2] / c[2]);
                    let sum = p0 + p1 + p2;
                    (1.0 / sum, [p0 / sum, p1 / sum])
                };
                let px = &mut g[(y - y0) * w + x];
                if (z as f32) < px.depth && (DIAGNOSTIC || m.covered(ti ^ ((mi as u32)<<20),t,[weights[0],weights[1],1.-weights[0]-weights[1]],x,y)) {
                    *px = GPix { depth: z as f32, mesh: mi as u16, tri: ti, b: weights.map(|v| v as f32) };
                }
            });
        }
        lin.clear();
        // Select the cached path once per band, not once per sample. The cached
        // band and G-buffer have identical layout: no coordinate division or lookup branch.
        if let Some(bgs) = &bgs {
            lin.extend(g.iter().zip(&bgs[y0*w..y1*w]).map(|(&p,&b)| {
                if p.mesh == u16::MAX { shade_background(b) } else { shade_mesh(p) }
            }));
        } else {
            lin.extend(g.iter().enumerate().map(|(i,&p)| {
                if p.mesh == u16::MAX { shade_background(sample(i % w,y0+i/w)) } else { shade_mesh(p) }
            }));
        }
        // Average supersamples in linear light, then encode once.
        for (oy, orow) in out.chunks_mut(ow).enumerate() {
            for (ox, o) in orow.iter_mut().enumerate() {
                let mut acc = [0f32; 3];
                for dy in 0..ss { let r = &lin[(oy * ss + dy) * w..]; for dx in 0..ss { let p = r[ox * ss + dx]; for k in 0..3 { acc[k] += p[k]; } } }
                *o = acc.map(|v| lin_to_srgb_fast(v * inv));
            }
        }
    };
    let chunk = ow * output_rows;
    let workers = rayon::current_num_threads();
    if max_workers >= workers {
        px.par_chunks_mut(chunk).enumerate().for_each(|(bi,out)| {
            GBUF.with(|g| SHADE.with(|l| draw(bi, out, &mut g.borrow_mut(), &mut l.borrow_mut())));
        });
    } else {
        // Each group reuses its own buffers across adjacent bands, then releases them:
        // rotating worker identities must not accumulate one large pair per pool thread.
        let bands = nb.div_ceil(max_workers);
        px.par_chunks_mut(chunk.saturating_mul(bands)).enumerate().for_each(|(gi,group)| {
            let (mut g, mut l) = (Vec::new(),Vec::new());
            for (i,out) in group.chunks_mut(chunk).enumerate() { draw(gi*bands+i,out,&mut g,&mut l); }
        });
    }
    Image { w: ow, h: oh, px }
}

#[cfg(test)]
mod png_maps {
    use super::*;
    #[test]
    fn texture_budget_includes_the_exporters_largest_supported_image() {
        assert_eq!(MAX_TEXTURE_PIXELS,67_108_864);
        // Header-only controls: the accepted 8192 square reaches the missing
        // image-data error, while one extra row hits the pixel limit first.
        // Neither case allocates a decoded large texture.
        for (height,limited) in [(8192,true),(8193,false)] {
            let mut header=Vec::new();
            {
                let mut enc=png::Encoder::new(&mut header,8192,height);
                enc.set_color(png::ColorType::Grayscale);
                enc.set_depth(png::BitDepth::Eight);
                let _writer=enc.write_header().unwrap();
            }
            let e=TextureMap::from_png(&header[..33],|p|p[0]).err().unwrap();
            let d=e.downcast_ref::<Diagnostic>();
            assert_eq!(d.is_some_and(|d|d.code=="image.pngPixelBudget"),!limited,"{e}");
            if !limited {
                let d=d.unwrap();
                assert_eq!(d.received.as_ref().unwrap()["pixels"],8192usize*height as usize);
                assert_eq!(d.allowed["pixels"]["maximum"],67_108_864);
            }
        }
    }
    #[test]
    fn embedded_texture_pixel_budget_precedes_converted_texels() {
        let png=Image::new(3,2,[120,80,50]).png();
        let converted=std::cell::Cell::new(0);
        let convert=|p:&[u8]| {converted.set(converted.get()+1);p[0]};
        let tex=TextureMap::from_png_limited(&png,6,convert).unwrap();
        assert_eq!((tex.w,tex.h,tex.data.len(),converted.get()),(3,2,6,6));
        converted.set(0);
        // The one-over policy also refuses the valid, tiny IHDR before
        // trying to consume the intentionally absent image data.
        for bytes in [&png[..],&png[..33]] {
            let refused=TextureMap::from_png_limited(bytes,5,convert);
            let e=refused.err().expect("one pixel above budget");
            let d=e.downcast_ref::<Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),("image.pngPixelBudget","/image/dimensions"));
            assert_eq!(d.received,Some(json!({"width":3,"height":2,"pixels":6})));
            assert_eq!(d.allowed["pixels"]["maximum"],5);
            assert_eq!(converted.get(),0);
        }
    }
    #[test]
    fn mixed_resolution_maps_sample_the_same_uv_in_their_own_grid() {
        fn png(w: usize, h: usize) -> Vec<u8> {
            let mut image = Image::new(w, h, [0; 3]);
            for (i, pixel) in image.px.iter_mut().enumerate() { *pixel = [(10 * i) as u8, 128, 255]; }
            image.png()
        }
        let (base, normal, orm) = (png(3, 2), png(1, 4), png(5, 1));
        let maps = Textures::from_png(&base, Some(&normal), Some(&orm)).unwrap();
        for (uv, ids) in [([0.6, 0.8], [4, 3, 3]), ([1., 1.], [5, 3, 4]), ([0., 0.], [0, 0, 0])] {
            let [u, v] = uv;
            assert_eq!(maps.base.texel(u, v), [srgb_to_lin(10 * ids[0]), srgb_to_lin(128), 1.0]);
            assert_eq!(maps.normal.as_ref().unwrap().texel(u, v), [(10 * ids[1]) as f32 / 127.5 - 1., 128. / 127.5 - 1., 1.]);
            assert_eq!(maps.occlusion.as_ref().unwrap().texel(u, v), (10 * ids[2]) as f32 / 255.);
        }
    }
}

#[cfg(test)]
mod raster_working_set {
    use super::*;

    #[test]
    fn threshold_is_inclusive_and_band_target_never_refuses_a_picture() {
        assert!(cached_background(CACHED_SAMPLES - 1));
        assert!(cached_background(CACHED_SAMPLES));
        assert!(!cached_background(CACHED_SAMPLES + 1));
        let normal = Options::default();
        assert!(cached_background(normal.width * normal.height * normal.supersample.pow(2)));
        for (w,h) in [(8000,6000), (crate::picture_size::MAX_PIXELS,1)] {
            let opts = Options { width:w, height:h, ..Default::default() };
            assert!(crate::picture_size::raster(w,h,2).is_ok());
            assert_eq!(band_plan(&opts,0), (1,1));
        }
        let large = Options { width:8000, height:6000, ..Default::default() };
        let (rows,bands) = band_plan(&large,SHEET_DRAW_TARGET.saturating_sub(fixed_bytes(&large)));
        assert!(fixed_bytes(&large) + rows*bands*one_row(&large) <= SHEET_DRAW_TARGET);
        assert!(!video_plan(&large).0 && video_plan(&large).1 < 16);
    }

    #[test]
    fn video_budget_counts_one_shared_background_and_two_frames() {
        for (w,h,share) in [(960,540,true),(1200,800,true),(1280,720,true),(1920,1080,true),
            (2560,1440,true),(3840,2160,true),(4000,3000,false),(8000,6000,false)] {
            let opts = Options {width:w,height:h,..Default::default()};
            let (keep,batch)=video_plan(&opts);
            assert_eq!(keep,share,"{w}x{h}");
            let bg=w*h*opts.supersample.pow(2)*size_of::<Bg>();
            let frame=frame_bytes(&opts)+16*one_row(&opts)+rgb_bytes(&opts);
            assert_eq!(keep,bg+2*frame<=DRAW_TARGET);
            assert!((1..=16).contains(&batch));
            assert!(frame*batch+if keep {bg} else {0}<=DRAW_TARGET);
            if keep { assert!(batch>=2); }
            if w==960 {assert_eq!(batch,16);}
        }
    }

    #[test]
    fn strip_shares_only_above_threshold_and_with_sheet_reserve() {
        for (w,h,share) in [(1200,800,false),(1024,1024,false),(1025,1024,true),
            (2400,1600,true),(3840,2160,true),(4000,3000,false),(8000,6000,false)] {
            let opts=Options {width:w,height:h,..Default::default()};
            assert_eq!(strip_can_share(&opts),share,"{w}x{h}");
        }
    }

    #[test]
    fn shared_video_background_matches_still_and_on_demand() {
        let mesh = [RenderMesh { positions:vec![-0.4,0.,0., 0.4,0.,0., 0.,0.8,0.],
            normals:[0.,0.,1.].repeat(3), indices:vec![0,1,2], ..Default::default() }];
        let cam = Camera { eye:[0.,0.5,1.8], target:[0.,0.3,0.], fov_deg:30., near:0.01, far:10. };
        for w in [1024,1025] {
            let opts=Options {width:w,height:1024,..Default::default()};
            let still=render(&mesh,&cam,&opts);
            let film=FixedCameraRaster::new(&cam,&opts);
            assert!(film.shared.is_some());
            assert_eq!(film.frame(&mesh,film.batch_size()).px,still.px);
            assert_eq!(render_projection(&mesh,&cam,&opts,None,DRAW_TARGET,Backdrop::Video(None)).px,still.px);
        }
    }

    #[test]
    fn draw_band_unwind_recovers_both_background_paths() {
        let mesh = [RenderMesh { positions:vec![-0.4,0.,0., 0.4,0.,0., 0.,0.8,0.],
            normals:[0.,0.,1.].repeat(3), indices:vec![0,1,2], ..Default::default() }];
        let cam = Camera { eye:[0.,0.5,1.8], target:[0.,0.3,0.], fov_deg:30., near:0.01, far:10. };
        for (width, height, cached) in [(97, 65, true), (1025, 1025, false)] {
            let opts = Options { width, height, shadows:false, ..Default::default() };
            assert_eq!(cached_background(width * height * opts.supersample.pow(2)), cached);
            let expected = render_projection(&mesh,&cam,&opts,None,SHEET_DRAW_TARGET,Backdrop::Still);
            FAIL_DRAW_BAND.with(|flag| flag.set(true));
            let result = std::panic::catch_unwind(|| render_projection(&mesh,&cam,&opts,None,SHEET_DRAW_TARGET,Backdrop::Still));
            assert!(result.is_err());
            let actual = render_projection(&mesh,&cam,&opts,None,SHEET_DRAW_TARGET,Backdrop::Still);
            assert_eq!(actual.px, expected.px);
        }
    }

    #[test]
    fn narrower_bands_preserve_triangle_rasterization_and_supersampling() {
        let mesh = RenderMesh { positions:vec![-0.4,0.,0., 0.4,0.,0., 0.,0.8,0.],
            normals:[0.,0.,1.].repeat(3), indices:vec![0,1,2], ..Default::default() };
        let cam = Camera { eye:[0.,0.5,1.8], target:[0.,0.3,0.], fov_deg:30., near:0.01, far:10. };
        let opts = Options { width:97,height:65,wire:true,..Default::default() };
        let mesh = [mesh];
        let full = render_projection(&mesh,&cam,&opts,None,SHEET_DRAW_TARGET,Backdrop::Still);
        let one_row = render_projection(&mesh,&cam,&opts,None,0,Backdrop::Still);
        assert!(full.px.iter().any(|p| *p != full.px[0]));
        assert_eq!(full.px,one_row.px);
    }
}

#[cfg(test)]
mod jpeg_review_tests {
    use super::*;

    #[test]
    fn jpeg_channels_have_independent_expected_values() {
        // Tiny generated 8x8 fixtures. Independently decoded reference RGB
        // from Pillow/libjpeg: [127,192,64], [193,128,220], gray 128.
        // Integer IDCT rounding may differ by a byte between implementations.
        let base=include_bytes!("../../gb-tools/tests/fixtures/foreign-render-color.jpg");
        let normal=include_bytes!("../../gb-tools/tests/fixtures/foreign-render-normal.jpg");
        let gray=include_bytes!("../../gb-tools/tests/fixtures/foreign-render-grayscale.jpg");
        let maps=Textures::from_images((base,Some("image/jpeg")),Some((normal,Some("image/jpeg"))),Some((gray,Some("image/jpeg")))).unwrap();
        assert_eq!((maps.base.w,maps.base.h),(8,8));
        for rgb in &maps.base.data {
            for (&actual,expected) in rgb.iter().zip([127u8,192,64]) {
                assert!(actual>=srgb_to_lin(expected-1) && actual<=srgb_to_lin(expected+1),"{actual}");
            }
        }
        for rgb in &maps.normal.as_ref().unwrap().data {
            for (&actual,expected) in rgb.iter().zip([193u8,128,220]) {
                assert!((actual-(expected as f32/127.5-1.)).abs()<=1.01/127.5,"{actual}");
            }
        }
        assert!(maps.occlusion.as_ref().unwrap().data.iter().all(|&x|(x-128./255.).abs()<=1.01/255.));
    }
}

#[cfg(test)]
mod sampler_review_tests {
    use super::*;

    #[test]
    fn repeat_mirror_and_clamp_include_negative_coordinates_and_exact_seams() {
        let map=TextureMap {w:2,h:2,data:vec![0,1,2,3]};
        assert_eq!(map.wrapped(1.25,-0.75,[10497,10497]),0);
        assert_eq!(map.wrapped(1.75,-0.25,[10497,10497]),3);
        assert_eq!(map.wrapped(1.,-1.,[10497,10497]),0);
        assert_eq!(map.wrapped(1.25,-0.75,[33648,33648]),3);
        assert_eq!(map.wrapped(-0.25,1.75,[33648,33648]),0);
        assert_eq!(map.wrapped(1.,-1.,[33648,33648]),3);
        assert_eq!(map.wrapped(1.25,-0.75,[33071,33071]),1);
        assert_eq!(map.wrapped(-0.25,1.75,[33071,33071]),2);
        assert_eq!(map.wrapped(1.,1.,[33071,33071]),3);
        assert_eq!(map.wrapped(1.25,-0.75,[10497,33071]),0);
    }
}

#[cfg(test)]
mod face_color_tests {
    use super::*;
    #[test]
    fn diagnostic_camera_roll_preserves_rigidly_rotated_geometry_and_default(){
        let mesh=RenderMesh{positions:vec![-0.7,-0.3,0.,0.5,-0.6,0.,0.1,0.8,0.],
            indices:vec![0,1,2],..Default::default()};
        let cam=Camera{eye:[0.,0.,4.],target:[0.,0.,0.],fov_deg:30.,near:0.04,far:40.};
        let opts=Options{width:128,height:96,..Default::default()};
        let colors=vec![vec![[230,40,20]]];
        let original=render_face_colors(std::slice::from_ref(&mesh),&cam,&opts,&colors).unwrap();
        let default=render_face_colors_with_up(std::slice::from_ref(&mesh),&cam,&opts,&colors,[0.,1.,0.]).unwrap();
        assert_eq!(original.px,default.px);
        let mut rotated=mesh;
        for p in rotated.positions.chunks_exact_mut(3){let (x,y)=(p[0],p[1]);p[0]=-y;p[1]=x;}
        let rolled=render_face_colors_with_up(&[rotated],&cam,&opts,&colors,[-1.,0.,0.]).unwrap();
        assert_eq!(original.px,rolled.px);
    }

    #[test]
    fn literal_face_color_not_shaded_and_reverse_face_visible() {
        let mesh=RenderMesh { positions:vec![-1.,-1.,0.,1.,-1.,0.,0.,1.,0.],
            indices:vec![0,2,1], ..Default::default() };
        let cam=Camera { eye:[0.,0.,4.],target:[0.,0.,0.],
            fov_deg:30.,near:0.04,far:40. };
        let opts=Options { width:100,height:100,supersample:2,..Default::default() };
        let col=[230,30,40];
        let img=render_face_colors(std::slice::from_ref(&mesh),&cam,&opts,&[vec![col]]).unwrap();
        let pixel=img.get(50,50);
        assert!((0..3).all(|k| u8::abs_diff(pixel[k], col[k])<=1),"{pixel:?}");
        assert!(render_face_colors(&[mesh],&cam,&opts,&[vec![]]).is_err());
    }
}

#[cfg(test)]
mod imported_alpha_tests {
    use super::*;

    #[test]
    fn stacked_half_transparent_cards_cover_more_samples() {
        let card=RenderMesh{positions:vec![-1.,-1.,0.,1.,-1.,0.,0.,1.,0.],
            normals:[0.,0.,1.].repeat(3), colors:[0.05,0.05,0.05].repeat(3),
            indices:vec![0,1,2], alpha_mode:AlphaMode::Blend, alpha_factor:0.5,
            ..Default::default()};
        let cam=Camera{eye:[0.,0.,4.],target:[0.,0.,0.],fov_deg:35.,near:0.01,far:10.};
        let opts=Options{width:64,height:64,supersample:1,ground:false,shadows:false,..Default::default()};
        let background=render_orthographic(&[],&cam,&opts,3.);
        let coverage=|count:usize| {
            let meshes:Vec<_>=(0..count).map(|i|{
                let mut m=card.clone();
                for p in m.positions.chunks_exact_mut(3) { p[2]=-(i as f32)*0.1; }
                m
            }).collect();
            let picture=render_orthographic(&meshes,&cam,&opts,3.);
            picture.px.iter().zip(&background.px).filter(|(a,b)|a!=b).count()
        };
        let (one,two,four)=(coverage(1),coverage(2),coverage(4));
        assert!(one>0&&one<two&&two<four,"covered samples: {one}, {two}, {four}");
    }

    #[test]
    fn hidden_cutouts_do_not_write_camera_or_shadow_depth() {
        let card=RenderMesh {positions:vec![-1.,-1.,0.,1.,-1.,0.,0.,1.,0.],
            normals:[0.,0.,1.].repeat(3),indices:vec![0,1,2], alpha_mode:AlphaMode::Mask(0.5),
            alpha_factor:0.,double_sided:true,..Default::default()};
        let cam=Camera{eye:[0.,0.,4.],target:[0.,0.,0.],fov_deg:35.,near:0.01,far:10.};
        let opts=Options{width:64,height:64,supersample:1,ground:false,shadows:false,..Default::default()};
        let hidden=render(std::slice::from_ref(&card),&cam,&opts);
        assert!(hidden.px.iter().all(|p|*p==hidden.px[0]));
        let light=norm([2.5,4.,3.]);
        let shadow=ShadowMap::build(std::slice::from_ref(&card),light,64);
        assert!(shadow.depth.iter().all(|z|z.is_infinite()));
        drop(shadow);
        let mut visible=card.clone();visible.alpha_factor=1.;
        let lit=render(std::slice::from_ref(&visible),&cam,&opts);
        assert_ne!(lit.px,hidden.px);
        let shadow=ShadowMap::build(std::slice::from_ref(&visible),light,64);
        assert!(shadow.depth.iter().any(|z|z.is_finite()));
        drop(shadow);
        visible.indices.swap(1,2);
        assert_ne!(render(&[visible],&cam,&opts).px,hidden.px,"transparent double-sided back face");
    }
    #[test]
    fn white_material_preserves_highlight_variation_in_actual_pixels() {
        let light=norm([2.5,4.,3.]);
        let n1=norm([0.1,0.9,0.7]);
        let n2=norm([0.4,0.9,0.5]);
        let mut mesh=RenderMesh {
            positions:vec![-1.,-1.,0.,1.,-1.,0.,0.,1.,0.],
            normals:[light,n1,n2].into_iter().flatten().map(|v|v as f32).collect(),
            colors:vec![1.;9],indices:vec![0,1,2],..Default::default()
        };
        let cam=Camera{eye:[0.,0.,4.],target:[0.,0.,0.],fov_deg:35.,near:0.01,far:10.};
        let opts=Options{width:128,height:128,supersample:1,ground:false,shadows:false,..Default::default()};
        let clay=render(std::slice::from_ref(&mesh),&cam,&opts);
        mesh.pbr=Some([0.85,0.]);
        let material=render(&[mesh],&cam,&opts);
        // The previous fixed shader clipped this visible white surface. On
        // those exact samples the revised material light retains variation.
        let highlights:Vec<_>=clay.px.iter().zip(&material.px).filter(|(a,_)|**a==[255;3]).map(|(_,b)|*b).collect();
        assert!(highlights.len()>100);
        assert!(highlights.iter().all(|p|*p!=[255;3]));
        assert!(highlights.iter().copied().collect::<std::collections::BTreeSet<_>>().len()>4);
    }

    #[test]
    fn fully_rough_environment_response_matches_analytic_fit() {
        let n=[0.,0.,1.];
        // No direct illumination, unit environment, face-on. Karis's
        // published fully rough limit gives F0 * 0.4524 - 0.0024.
        // This distinguishes the integrated lobe from pointwise Fresnel
        // for both a black dielectric and a colored conductor.
        for (albedo,metallic) in [([0.;3],0.),([0.2,0.5,0.8],1.)] {
            let actual=shade_pbr(albedo,n,n,n,[1.;3],0.,1.,1.,1.,metallic);
            for c in 0..3 {
                let f0=0.04*(1.0-metallic)+albedo[c]*metallic;
                let expected=(f0*0.4524-0.0024)*0.45;
                assert!((actual[c]-expected).abs()<1e-10);
            }
        }
    }

}
