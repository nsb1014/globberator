//! Bake the dense clay onto the LOD0 atlas: for each covered texel, rays
//! along ±normal find the nearest dense surface; its normal (tangent space,
//! glTF convention), colour and AO are written. Empty texels are dilated.
use crate::bvh::Bvh;
use crate::lod::Lod;
use gb_core::math::*;
use rayon::prelude::*;
use serde_json::{json, Value};

pub struct DenseRef<'a> { pub positions: &'a [f32], pub normals: &'a [f32], pub colors: &'a [f32], pub indices: &'a [u32],
    /// Flat index count of the original host before cover geometry.
    pub host: usize,
    /// Vertex count of that same host, even if all cover pieces were omitted.
    pub host_vertices: usize,
    /// Which surface each vertex is on (see `surfaces`).
    pub surface: &'a [u32] }

/// A number for each separately meshed surface, on every dense vertex: one for
/// each connected piece of clay, and one for each plate, sheet or kept model.
pub fn surfaces(asset: &gb_rig::Asset) -> Vec<u32> {
    let n = asset.positions.len() / 3;
    let mut up: Vec<u32> = (0..n as u32).collect();
    fn top(up: &mut [u32], mut x: u32) -> u32 { while up[x as usize] != x { up[x as usize] = up[up[x as usize] as usize]; x = up[x as usize]; } x }
    for t in asset.indices.chunks_exact(3) {
        for k in 1..3 { let (a, b) = (top(&mut up, t[0]), top(&mut up, t[k])); up[a.max(b) as usize] = a.min(b); }
    }
    // A kept model may split its vertices at hard edges, and is one surface all the same.
    let host_end = asset.cover.first().map_or(n, |p| p.vertices.start);
    for (i, &a) in asset.mesh_start.iter().enumerate() {
        for v in a..asset.mesh_start.get(i + 1).copied().unwrap_or(host_end).min(host_end) { up[v] = a as u32; }
    }
    (0..n as u32).map(|v| top(&mut up, v)).collect()
}

pub struct Maps { pub size: usize, pub normal: Vec<u8>, pub color: Vec<u8>, pub orm: Vec<u8>, pub stats: Value }

fn diagonal(p: &[f32]) -> f64 {
    let (lo, hi) = gb_rig::asset::bounds_of(p);
    len(sub(hi, lo))
}

/// Resource caps on the work of the AO pass; defaults use 32 rays per vertex.
pub const MAX_AO_RAYS: usize = 1024;
pub const MAX_AO_EVALUATIONS: u128 = 256_000_000;

pub fn validate_ao_rays(rays: usize) -> anyhow::Result<()> {
    if !(1..=MAX_AO_RAYS).contains(&rays) {
        return Err(gb_core::diagnostic::Diagnostic::error("build.aoRaysRange","build","--ao-rays","AO ray count outside supported range",
            Some(serde_json::json!(rays)),serde_json::json!({"type":"integer","minimum":1,"maximum":MAX_AO_RAYS,"unit":"rays per vertex"})).into());
    }
    Ok(())
}

/// Count before allocating directions, the BVH, or starting raycasts.
pub fn validate_ao_work(vertices: usize, rays: usize) -> anyhow::Result<()> {
    validate_ao_rays(rays)?;
    // Widen first: the multiplication cannot overflow for usize inputs
    // (rays is bounded above even on a 64-bit host).
    let evaluations = vertices as u128 * rays as u128;
    if evaluations>MAX_AO_EVALUATIONS {
        return Err(gb_core::diagnostic::Diagnostic::error("build.aoWorkBudget","build","--ao-rays","AO ray evaluation budget exceeded",
            Some(serde_json::json!({"rays":rays,"vertices":vertices,"evaluations":if evaluations<=u64::MAX as u128{serde_json::json!(evaluations as u64)}else{serde_json::json!(evaluations.to_string())}})),
            serde_json::json!({"evaluations":{"maximum":MAX_AO_EVALUATIONS as u64}})).into());
    }
    Ok(())
}

impl DenseRef<'_> {
    pub fn has_cover(&self) -> bool { self.host_vertices < self.positions.len()/3 }
    /// Validate the structural partition before slicing or constructing a BVH.
    pub fn validate(&self) -> anyhow::Result<()> {
        let n=self.positions.len()/3;
        anyhow::ensure!(self.positions.len()%3==0 && self.normals.len()==self.positions.len()
            && self.colors.len()==self.positions.len() && self.surface.len()==n,
            "bake dense attributes have inconsistent lengths");
        anyhow::ensure!(self.host_vertices>0 && self.host_vertices<=n && self.host>0
            && self.host<=self.indices.len() && self.host%3==0 && self.indices.len()%3==0,
            "bake host partition has invalid counts");
        anyhow::ensure!(self.indices[..self.host].iter().all(|&v|(v as usize)<self.host_vertices)
            && self.indices[self.host..].iter().all(|&v|(v as usize)>=self.host_vertices && (v as usize)<n),
            "bake indices cross the host/cover partition or are out of bounds");
        Ok(())
    }
    fn body_diagonal(&self) -> f64 { diagonal(&self.positions[..3*self.host_vertices]) }
    // No-cover inputs keep the original bounds, including unreferenced host
    // vertices. A discarded piece must not change the ray horizon either.
    fn shown_diagonal(&self) -> f64 {
        if !self.has_cover() { return diagonal(self.positions) }
        let (mut lo,mut hi)=gb_rig::asset::bounds_of(&self.positions[..3*self.host_vertices]);
        for &i in &self.indices[self.host..] {
            for k in 0..3 {
                let p=self.positions[3*i as usize+k] as f64;
                lo[k]=lo[k].min(p);
                hi[k]=hi[k].max(p);
            }
        }
        len(sub(hi,lo))
    }
    fn body_bvh(&self) -> Option<Bvh> {
        // With no retained cover faces, the existing BVH already contains
        // only host faces. No additional allocation on the no-cover path.
        (self.host<self.indices.len()).then(||Bvh::new(&self.positions[..3*self.host_vertices],&self.indices[..self.host]))
    }
}

/// Hemisphere AO per dense vertex (1 = open), cosine-weighted Fibonacci rays.
pub fn vertex_ao(d: &DenseRef, bvh: &Bvh, rays: usize) -> anyhow::Result<Vec<f32>> {
    validate_ao_work(d.positions.len() / 3, rays)?;
    d.validate()?;
    let body=d.body_bvh();
    Ok(vertex_ao_partitioned(d,bvh,body.as_ref(),rays))
}

fn vertex_ao_partitioned(d:&DenseRef,bvh:&Bvh,body:Option<&Bvh>,rays:usize)->Vec<f32> {
    let dist=d.shown_diagonal()*0.08;
    let body_dist=if d.has_cover(){d.body_diagonal()*0.08}else{dist};
    let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let dirs: Vec<V3> = (0..rays).map(|i| {
        let r = ((i as f64 + 0.5) / rays as f64).sqrt();
        let phi = i as f64 * golden;
        [r * phi.cos(), r * phi.sin(), (1.0 - r * r).sqrt()]
    }).collect();
    (0..d.positions.len() / 3).into_par_iter().map(|v| {
        let (bvh,dist)=if v<d.host_vertices {(body.unwrap_or(bvh),body_dist)}else{(bvh,dist)};
        let eps=dist*1e-3;
        let n = norm([d.normals[3 * v] as f64, d.normals[3 * v + 1] as f64, d.normals[3 * v + 2] as f64]);
        let base = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let t1 = norm(cross(base, n));
        let t2 = cross(n, t1);
        let twist = (v as f64 * 2.399963) % std::f64::consts::TAU;
        let (c, s) = (twist.cos(), twist.sin());
        let o = [d.positions[3 * v] as f64 + n[0] * eps * 4.0, d.positions[3 * v + 1] as f64 + n[1] * eps * 4.0, d.positions[3 * v + 2] as f64 + n[2] * eps * 4.0];
        let mut open = 0.0;
        for [dx0, dy0, dz] in &dirs {
            let (dx, dy) = (dx0 * c - dy0 * s, dx0 * s + dy0 * c);
            let dir = [t1[0] * dx + t2[0] * dy + n[0] * dz, t1[1] * dx + t2[1] * dy + n[1] * dz, t1[2] * dx + t2[2] * dy + n[2] * dz];
            open += match bvh.raycast(o, dir, eps, dist) { Some(h) => h.t / dist, None => 1.0 };
        }
        (open / rays as f64) as f32
    }).collect()
}

fn bary3(p: V3, pos: &[f32], f: [u32; 3]) -> V3 {
    let g = |i: u32| { let i = 3 * i as usize; [pos[i] as f64, pos[i + 1] as f64, pos[i + 2] as f64] };
    let a = g(f[0]);
    let (v0, v1, v2) = (sub(g(f[1]), a), sub(g(f[2]), a), sub(p, a));
    let (d00, d01, d11, d20, d21) = (dot(v0, v0), dot(v0, v1), dot(v1, v1), dot(v2, v0), dot(v2, v1));
    let den = d00 * d11 - d01 * d01;
    let den = if den == 0.0 { 1e-30 } else { den };
    let v = (d11 * d20 - d01 * d21) / den;
    let w = (d00 * d21 - d01 * d20) / den;
    [1.0 - v - w, v, w]
}

fn linear_to_srgb(c: f64) -> f64 { if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } }

/// What is kept for each texel: a normal, a color, openness and roughness.
const WIDE: usize = 8;

pub fn bake_maps(dense: &DenseRef, low: &Lod, size: usize, ao_rays: usize, roughness: f64, mut coat: Option<&mut crate::material::Coat>) -> anyhow::Result<Maps> {
    crate::lod::validate_texture_size(size)?;
    validate_ao_work(dense.positions.len() / 3, ao_rays)?;
    dense.validate()?;
    let begin = std::time::Instant::now();
    let cage=dense.shown_diagonal()*0.03;
    let body_cage=if dense.has_cover(){dense.body_diagonal()*0.03}else{cage};
    let bvh = Bvh::new(dense.positions, dense.indices);
    let body=dense.body_bvh();
    let bvh_done = std::time::Instant::now();
    let ao = vertex_ao_partitioned(dense,&bvh,body.as_ref(),ao_rays);
    let ao_done = std::time::Instant::now();
    let texels = size * size;
    // Rasterize: owner triangle per texel (first triangle wins, as the reference does).
    let (lp, ln, uv, li, lt) = (
        &low.positions,
        &low.normals,
        &low.uvs,
        &low.indices,
        &low.tangents,
    );
    let sz = size as f64;
    // About how wide a texel is on the model.
    let (mut skin, mut chart) = (0.0, 0.0);
    for f in li.chunks_exact(3) {
        let [a, b, c] = [f[0], f[1], f[2]].map(|v| v as usize);
        let p = |v: usize| [lp[3 * v] as f64, lp[3 * v + 1] as f64, lp[3 * v + 2] as f64];
        let q = |v: usize| [uv[2 * v] as f64 * sz, uv[2 * v + 1] as f64 * sz, 0.0];
        skin += len(cross(sub(p(b), p(a)), sub(p(c), p(a))));
        chart += len(cross(sub(q(b), q(a)), sub(q(c), q(a))));
    }
    let texel = (skin / f64::max(chart, 1e-30)).sqrt();
    if let Some(c) = &mut coat { c.resolve(texel); }
    let coat = coat.as_deref();
    const ROWS: usize = 16;
    let mut bands = vec![Vec::new(); size.div_ceil(ROWS)];
    for (fi, f) in li.chunks_exact(3).enumerate() {
        let (a, b, c) = (f[0] as usize, f[1] as usize, f[2] as usize);
        let (ax, ay, bx, by, cx, cy) = (
            uv[2 * a] as f64 * sz,
            uv[2 * a + 1] as f64 * sz,
            uv[2 * b] as f64 * sz,
            uv[2 * b + 1] as f64 * sz,
            uv[2 * c] as f64 * sz,
            uv[2 * c + 1] as f64 * sz,
        );
        let x0 = ax.min(bx).min(cx).floor().max(0.0) as usize;
        let x1 = (ax.max(bx).max(cx).ceil() as usize).min(size - 1);
        let y0 = ay.min(by).min(cy).floor().max(0.0) as usize;
        let y1 = (ay.max(by).max(cy).ceil() as usize).min(size - 1);
        let d = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
        if d.abs() < 1e-20 {
            continue;
        }
        if y0 > y1 || x0 > x1 {
            continue;
        }
        for band in &mut bands[y0 / ROWS..=y1 / ROWS] {
            band.push((fi, ax, ay, bx, by, cx, cy, x0, x1, y0, y1, d));
        }
    }
    let raster_done = std::time::Instant::now();
    let mut filled = vec![0u8; texels];
    let mut data = vec![0f32; texels * WIDE];
    let (hits, misses, recovered) = filled
        .par_chunks_mut(ROWS * size)
        .zip(data.par_chunks_mut(ROWS * size * WIDE))
        .zip(bands.par_iter())
        .enumerate()
        .map(|(row, ((filled, data), faces))| {
            let start = row * ROWS;
            let end = (start + ROWS).min(size);
            let mut owner = vec![(u32::MAX, [0f64; 3]); filled.len()];
            // Face order is unchanged; binning only cuts rows into disjoint bands.
            for &(fi, ax, ay, bx, by, cx, cy, x0, x1, y0, y1, d) in faces {
                for y in y0.max(start)..=y1.min(end - 1) {
                    for x in x0..=x1 {
                        let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                        let u = ((by - cy) * (px - cx) + (cx - bx) * (py - cy)) / d;
                        let v = ((cy - ay) * (px - cx) + (ax - cx) * (py - cy)) / d;
                        let w = 1.0 - u - v;
                        if u < -1e-4 || v < -1e-4 || w < -1e-4 {
                            continue;
                        }
                        let t = (y - start) * size + x;
                        if owner[t].0 == u32::MAX {
                            owner[t] = (fi as u32, [u, v, w]);
                        }
                    }
                }
            }
            let mut hits = 0usize;
            let mut misses = 0usize;
            let mut recovered = 0usize;
            for (idx, (fi, w)) in owner.into_iter().enumerate() {
                if fi == u32::MAX {
                    continue;
                }
                let f = &li[3 * fi as usize..3 * fi as usize + 3];
                let (a, b, c) = (f[0] as usize, f[1] as usize, f[2] as usize);
                let [wa, wb, wc] = w;
                let mix3 = |arr: &[f32], s: usize, k: usize| {
                    wa * arr[s * a + k] as f64
                        + wb * arr[s * b + k] as f64
                        + wc * arr[s * c + k] as f64
                };
                let p = [mix3(lp, 3, 0), mix3(lp, 3, 1), mix3(lp, 3, 2)];
                let n = norm([mix3(ln, 3, 0), mix3(ln, 3, 1), mix3(ln, 3, 2)]);
                let t0 = [mix3(lt, 4, 0), mix3(lt, 4, 1), mix3(lt, 4, 2)];
                let t = norm(sub(t0, scale(n, dot(t0, n))));
                let bt = scale(cross(n, t), lt[4 * a + 3] as f64);
                // Only the surface this triangle was made from: another may lie on it.
                let source=low.source[a] as usize;
                let (bvh,cage)=if source<dense.host_vertices {(body.as_ref().unwrap_or(&bvh),body_cage)}else{(&bvh,cage)};
                let own = dense.surface[source];
                let keep = |face: usize| dense.surface[bvh.face(face)[0] as usize] == own;
                let out = bvh.raycast_on(p, n, 0.0, cage, keep);
                let inn = bvh.raycast_on(p, scale(n, -1.0), 0.0, cage, keep);
                let best = match (out, inn) {
                    (Some(o), Some(i)) => Some(if i.t < o.t { i } else { o }),
                    (o, i) => o.or(i),
                };
                let best = best.or_else(|| {
                    let hit = bvh.closest_facing(p, n, cage, keep);
                    recovered += usize::from(hit.is_some());
                    hit
                });
                let (h, col, o, rough, hit) = if let Some(hh) = best {
                    let fd = bvh.face(hh.face);
                    let [ua, ub, uc] = bary3(hh.point, dense.positions, fd);
                    let m = |arr: &[f32], k: usize| {
                        ua * arr[3 * fd[0] as usize + k] as f64
                            + ub * arr[3 * fd[1] as usize + k] as f64
                            + uc * arr[3 * fd[2] as usize + k] as f64
                    };
                    let hn = norm([
                        m(dense.normals, 0),
                        m(dense.normals, 1),
                        m(dense.normals, 2),
                    ]);
                    let o = ua * ao[fd[0] as usize] as f64
                        + ub * ao[fd[1] as usize] as f64
                        + uc * ao[fd[2] as usize] as f64;
                    let col = [m(dense.colors, 0), m(dense.colors, 1), m(dense.colors, 2)];
                    match coat {
                        Some(c) => {
                            let s = c.shade(hh.point, hn, fd, [ua, ub, uc], col, roughness, o, texel);
                            (s.normal, s.color, s.openness, s.roughness, true)
                        }
                        None => (hn, col, o, roughness, true),
                    }
                } else {
                    let (sa, sb, sc) = (
                        low.source[a] as usize,
                        low.source[b] as usize,
                        low.source[c] as usize,
                    );
                    let m = |k: usize| {
                        wa * dense.colors[3 * sa + k] as f64
                            + wb * dense.colors[3 * sb + k] as f64
                            + wc * dense.colors[3 * sc + k] as f64
                    };
                    let col = [m(0), m(1), m(2)];
                    let o = wa * ao[sa] as f64 + wb * ao[sb] as f64 + wc * ao[sc] as f64;
                    match coat {
                        Some(c) => {
                            let at = |v: usize| [0, 1, 2].map(|k| dense.positions[3 * v + k] as f64);
                            let q = add(add(scale(at(sa), wa), scale(at(sb), wb)), scale(at(sc), wc));
                            let s = c.shade(q, n, [sa, sb, sc].map(|v| v as u32), w, col, roughness, o, texel);
                            (s.normal, s.color, s.openness, s.roughness, false)
                        }
                        None => (n, col, o, roughness, false),
                    }
                };
                filled[idx] = 1;
                if hit {
                    hits += 1;
                } else {
                    misses += 1;
                }
                let pixel = &mut data[WIDE * idx..WIDE * idx + WIDE];
                pixel[..3].copy_from_slice(&[
                    dot(h, t) as f32,
                    dot(h, bt) as f32,
                    dot(h, n) as f32,
                ]);
                pixel[3..6].copy_from_slice(&col.map(|x| x as f32));
                pixel[6] = o as f32;
                pixel[7] = rough as f32;
            }
            (hits, misses, recovered)
        })
        .reduce(|| (0, 0, 0), |(a, b, c), (x, y, z)| (a + x, b + y, c + z));
    let shade_done = std::time::Instant::now();
    let covered = hits + misses;
    dilate(size, &mut filled, &mut data, WIDE, 16);
    let dilate_done = std::time::Instant::now();
    let mut mean = [0f64; 4];
    let mut nf = 0usize;
    for t in 0..texels {
        if filled[t] != 0 {
            nf += 1;
            for k in 0..3 {
                mean[k] += data[WIDE * t + 3 + k] as f64;
            }
            mean[3] += data[WIDE * t + 6] as f64;
        }
    }
    let nf = nf.max(1) as f64;
    let q = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut normal = vec![0u8; texels * 4];
    let mut color = vec![0u8; texels * 4];
    let mut orm = vec![0u8; texels * 4];
    let bg = [
        q(linear_to_srgb(mean[0] / nf)),
        q(linear_to_srgb(mean[1] / nf)),
        q(linear_to_srgb(mean[2] / nf)),
        255,
    ];
    let bg_orm = [q(mean[3] / nf), q(roughness), 0, 255];
    normal
        .par_chunks_exact_mut(4)
        .zip(color.par_chunks_exact_mut(4))
        .zip(orm.par_chunks_exact_mut(4))
        .enumerate()
        .for_each(|(t, ((normal, color), orm))| {
            if filled[t] == 0 {
                normal.copy_from_slice(&[128, 128, 255, 255]);
                color.copy_from_slice(&bg);
                orm.copy_from_slice(&bg_orm);
                return;
            }
            let dd = &data[WIDE * t..WIDE * t + WIDE];
            let (nx, ny, nz) = (dd[0] as f64, dd[1] as f64, (dd[2] as f64).max(0.0));
            let l = hypot3(nx, ny, nz);
            let l = if l == 0. { 1. } else { l };
            let (nx, ny, nz) = (nx / l, ny / l, nz / l);
            let (r, g, b, o) = (dd[3] as f64, dd[4] as f64, dd[5] as f64, dd[6] as f64);
            normal.copy_from_slice(&[q(nx * 0.5 + 0.5), q(ny * 0.5 + 0.5), q(nz * 0.5 + 0.5), 255]);
            color.copy_from_slice(&[
                q(linear_to_srgb(r)),
                q(linear_to_srgb(g)),
                q(linear_to_srgb(b)),
                255,
            ]);
            orm.copy_from_slice(&[q(o), q(dd[7] as f64), 0, 255]);
        });
    let encode_done = std::time::Instant::now();
    Ok(Maps {
        size,
        normal,
        color,
        orm,
        stats: json!({"texels": covered, "coverage": covered as f64 / texels as f64, "primaryRayMisses": misses + recovered, "closestPointRecoveries": recovered, "unmappedTexels": misses, "missRate": if covered > 0 { misses as f64 / covered as f64 } else { 0.0 }, "cage": cage, "timingsMs": {"bvh": (bvh_done-begin).as_millis() as u64, "ao": (ao_done-bvh_done).as_millis() as u64, "bin": (raster_done-ao_done).as_millis() as u64, "rasterAndShade": (shade_done-raster_done).as_millis() as u64,"dilate": (dilate_done-shade_done).as_millis() as u64, "pack": (encode_done-dilate_done).as_millis() as u64}}),
    })
}

/// Grow identical 8-neighbour rings without cloning or scanning the entire
/// RGBA data on every pass. A layer may only average older layers, in y/x
/// order, so propagation is independent of frontier insertion order.
fn dilate(size: usize, filled: &mut [u8], data: &mut [f32], c: usize, passes: u8) {
    if passes == 0 {
        return;
    }
    let mut frontier = Vec::new();
    for y in 0..size {
        for x in 0..size {
            let t = y * size + x;
            if filled[t] != 0 {
                continue;
            }
            let xs = x.saturating_sub(1)..=(x + 1).min(size - 1);
            if (y.saturating_sub(1)..=(y + 1).min(size - 1))
                .any(|yy| xs.clone().any(|xx| filled[yy * size + xx] == 1))
            {
                filled[t] = 2;
                frontier.push(t);
            }
        }
    }
    let mut next = Vec::new();
    for layer in 2..=passes + 1 {
        for t in frontier.drain(..) {
            let (x, y) = (t % size, t / size);
            let mut sum = [0f64; 8];
            let mut n = 0;
            for yy in y.saturating_sub(1)..=(y + 1).min(size - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(size - 1) {
                    let s = yy * size + xx;
                    if filled[s] == 0 {
                        if layer <= passes {
                            filled[s] = layer + 1;
                            next.push(s);
                        }
                    } else if filled[s] < layer {
                        n += 1;
                        for k in 0..c {
                            sum[k] += data[s * c + k] as f64;
                        }
                    }
                }
            }
            for k in 0..c {
                data[t * c + k] = (sum[k] / n as f64) as f32;
            }
        }
        if next.is_empty() {
            break;
        }
        std::mem::swap(&mut frontier, &mut next);
    }
}

pub fn encode_png(size: usize, rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    {
        let mut enc = png::Encoder::new(&mut out, size as u32, size as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(rgba).unwrap();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dilation_matches_snapshot_oracle() {
        let size = 29usize;
        let n = size * size;
        for passes in [0, 1, 4, 16] {
            let mut mask: Vec<_> = (0..n)
                .map(|t| u8::from(t % 89 == 2 || t % 113 == 112 || (45..51).contains(&t)))
                .collect();
            let mut data: Vec<_> = (0..n * 7).map(|i| ((i * 97) % 257) as f32 / 113.).collect();
            let mut expected = data.clone();
            let mut old_mask = mask.clone();
            for _ in 0..passes {
                let last = old_mask.clone();
                let src = expected.clone();
                for t in 0..n {
                    if last[t] != 0 {
                        continue;
                    }
                    let (x, y) = (t % size, t / size);
                    let mut count = 0;
                    let mut sums = [0f64; 7];
                    for yy in y.saturating_sub(1)..=(y + 1).min(size - 1) {
                        for xx in x.saturating_sub(1)..=(x + 1).min(size - 1) {
                            let j = yy * size + xx;
                            if last[j] == 0 {
                                continue;
                            }
                            count += 1;
                            for k in 0..7 {
                                sums[k] += src[7 * j + k] as f64;
                            }
                        }
                    }
                    if count > 0 {
                        old_mask[t] = 1;
                        for k in 0..7 {
                            expected[7 * t + k] = (sums[k] / count as f64) as f32;
                        }
                    }
                }
            }
            dilate(size, &mut mask, &mut data, 7, passes);
            assert_eq!(
                mask.into_iter()
                    .map(|i| u8::from(i != 0))
                    .collect::<Vec<_>>(),
                old_mask
            );
            assert_eq!(data, expected);
        }
    }
}
