//! Evaluates recipe `material` layers for base-color previews and texture baking.
//! A baked pattern is many small tiles set on
//! the skin, each turned the way the skin flows there, so it has no seams
//! where the texture does and nothing to unwrap.
use anyhow::{bail, Result};
use gb_core::math::*;
use gb_rig::{material::{Cover, Pattern}, Asset};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::HashMap;

/// More tiles than this take too long and too much memory.
const MOST: f64 = 400_000.0;
/// How close two tiles may be, as a share of a tile.
const APART: f64 = 0.72;

struct Tile { at: V3, normal: V3, along: V3, across: V3, luck: f64, surface: u32 }

struct Layer<'a> {
    cover: &'a Cover,
    /// On each dense vertex, how much of the layer shows.
    weight: Vec<f32>,
    size: f64,
    length: f64,
    depth: f64,
    cell: f64,
    tiles: Vec<Tile>,
    grid: HashMap<[i32; 3], Vec<u32>>,
}

pub struct Coat<'a> { layers: Vec<Layer<'a>>, surface: &'a [u32], pub report: Value }

/// What a layer stack does at one texel.
pub struct Shade { pub color: V3, pub roughness: f64, pub normal: V3, pub openness: f64 }

fn at(p: &[f32], i: usize) -> V3 { [p[3 * i] as f64, p[3 * i + 1] as f64, p[3 * i + 2] as f64] }
fn flat(v: V3, n: V3) -> V3 { sub(v, scale(n, dot(v, n))) }
fn linear(c: f64) -> f64 { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }
fn blend_color(color: &mut V3, target: V3, show: f64) {
    for k in 0..3 { color[k] += (target[k] - color[k]) * show; }
}
fn smooth(x: f64) -> f64 { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) }

/// A repeatable number from 0 to 1.
fn chance(mut x: u64) -> f64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Which way each bone's skin flows: outward along a limb or a part, and
/// from nose to tail along the body.
fn bone_flow(asset: &Asset, count: usize) -> Vec<V3> {
    let lay = &asset.layout;
    let roots: Vec<&str> = lay.limbs.iter().filter_map(|(_, l)| l.bones.first().map(String::as_str))
        .chain(lay.parts.iter().filter(|p| p.bone.starts_with(p.uid.as_str())).map(|p| p.bone.as_str())).collect();
    let (mut out, mut outward) = (vec![[0.0, 0.0, -1.0]; count], vec![false; count]);
    for b in 0..count {
        let bone = &asset.bones[b];
        let up = bone.parent.filter(|p| *p < count);
        outward[b] = roots.contains(&bone.name.as_str()) || up.is_some_and(|p| outward[p]);
        let next = (0..count).filter(|&c| asset.bones[c].parent == Some(b) && (outward[b] || !roots.contains(&asset.bones[c].name.as_str())))
            .fold([0.0; 3], |a, c| add(a, sub(asset.bones[c].rest, bone.rest)));
        let way = if len(next) > 1e-9 { norm(next) } else if let Some(p) = up { out[p] } else { out[b] };
        out[b] = if !outward[b] && way[2] > 0.0 { scale(way, -1.0) } else { way };
    }
    out
}

/// The same on each vertex, along the skin and even from one to the next.
fn vertex_flow(asset: &Asset, bones: usize) -> Vec<V3> {
    let of = bone_flow(asset, bones);
    let n = asset.positions.len() / 3;
    let mut flow: Vec<V3> = (0..n).into_par_iter().map(|v| {
        let w = (4 * v..4 * v + 4).fold([0.0; 3], |a, k| add(a, scale(of.get(asset.skin_index[k] as usize).copied().unwrap_or([0.0; 3]), asset.skin_weight[k] as f64)));
        flat(w, at(&asset.normals, v))
    }).collect();
    let mut near: Vec<Vec<u32>> = vec![vec![]; n];
    for t in asset.indices.chunks_exact(3) { for k in 0..3 { near[t[k] as usize].push(t[(k + 1) % 3]); } }
    for _ in 0..24 {
        flow = (0..n).into_par_iter().map(|v| flat(near[v].iter().fold(flow[v], |a, &u| add(a, flow[u as usize])), at(&asset.normals, v))).map(|f| scale(f, 1.0 / len(f).max(1.0))).collect();
    }
    (0..n).into_par_iter().map(|v| {
        let nrm = at(&asset.normals, v);
        [flow[v], flat([0.0, 0.0, -1.0], nrm), flat([0.0, -1.0, 0.0], nrm)].into_iter().find(|f| len(*f) > 1e-3).map_or([1.0, 0.0, 0.0], norm)
    }).collect()
}

impl Layer<'_> {
    fn key(&self, p: V3) -> [i32; 3] { p.map(|x| (x / self.cell).floor() as i32) }

    /// Every tile within `reach` cells of a point, and some beyond.
    fn near(&self, p: V3, reach: i32) -> impl Iterator<Item = &Tile> {
        let (k, n) = (self.key(p), 2 * reach + 1);
        (0..n * n * n).filter_map(move |d| self.grid.get(&[k[0] + d % n - reach, k[1] + d / n % n - reach, k[2] + d / (n * n) - reach])).flatten().map(|&i| &self.tiles[i as usize])
    }

    /// Where a point falls on a tile: along it and across it, in tiles.
    fn on(&self, t: &Tile, p: V3) -> (f64, f64) {
        let d = sub(p, t.at);
        (dot(d, t.along) / self.length, dot(d, t.across) / self.size)
    }

    /// Whether a tile and a point are on the same stretch of skin, and not on
    /// two that lie over each other.
    fn same(&self, t: &Tile, p: V3, normal: V3, surface: u32) -> bool {
        t.surface == surface && dot(t.normal, normal) > 0.2 && dot(sub(p, t.at), t.normal).abs() < 0.75 * self.cell
    }

    /// Spread tiles over the triangles the layer covers, no two too close.
    fn spread(&mut self, asset: &Asset, flow: &[V3], surface: &[u32], seed: u64) -> Result<()> {
        let faces: Vec<(usize, f64)> = asset.indices.chunks_exact(3).enumerate().filter(|(_, t)| t.iter().any(|&v| self.weight[v as usize] > 0.0)).map(|(i, t)| {
            let [a, b, c] = [0, 1, 2].map(|k| at(&asset.positions, t[k] as usize));
            (i, 0.5 * len(cross(sub(b, a), sub(c, a))))
        }).collect();
        let area: f64 = faces.iter().map(|f| f.1).sum();
        let want = area / (self.size * self.length);
        if want > MOST { bail!(gb_core::diagnostic::Diagnostic::error("material.tileBudget",&self.cover.name,format!("/material/{}/size",gb_core::diagnostic::pointer(&self.cover.name)),"tile budget exceeded",Some(serde_json::json!({"tiles":want,"size":self.size,"length":self.length,"area":area})),serde_json::json!({"tiles":{"maximum":MOST}}))); }
        // Enough tries at each spot that few gaps are left.
        let step = self.size * self.length / 14.0;
        let (mut left, mut tried) = (0.0, seed << 32);
        for (f, area) in faces {
            left += area / step;
            while left >= 1.0 {
                left -= 1.0;
                tried += 3;
                let (mut u, mut v) = (chance(tried), chance(tried + 1));
                if u + v > 1.0 { u = 1.0 - u; v = 1.0 - v; }
                let w = [1.0 - u - v, u, v];
                let t = &asset.indices[3 * f..3 * f + 3];
                let mix = |of: &dyn Fn(usize) -> V3| (0..3).fold([0.0; 3], |a, k| add(a, scale(of(t[k] as usize), w[k])));
                let (p, normal) = (mix(&|v| at(&asset.positions, v)), norm(mix(&|v| at(&asset.normals, v))));
                let along = flat(self.cover.flow.unwrap_or_else(|| mix(&|v| flow[v])), normal);
                // Where the chosen direction points straight into the skin, any way will do.
                let along = if len(along) > 1e-6 { norm(along) } else { norm(cross(normal, if normal[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] })) };
                let on = surface[t[0] as usize];
                if self.near(p, 1).any(|q| { let (a, b) = self.on(q, p); hypot2(a, b) < APART && self.same(q, p, normal, on) }) { continue; }
                let key = self.key(p);
                self.grid.entry(key).or_default().push(self.tiles.len() as u32);
                self.tiles.push(Tile { at: p, normal, along, across: cross(normal, along), luck: chance(tried + 2), surface: on });
            }
        }
        Ok(())
    }

    /// The tiles that can reach within `margin` of a point.
    fn close<'t>(&'t self, p: V3, normal: V3, surface: u32, margin: f64, out: &mut Vec<&'t Tile>) {
        out.clear();
        out.extend(self.near(p, 1).filter(|t| {
            let (a, b) = self.on(t, p);
            a.abs() < 0.9 + margin / self.length && b.abs() < 0.85 + margin / self.size && self.same(t, p, normal, surface)
        }));
    }

    /// How high the pattern stands at a point, 0 to 1, and the luck of the tile on top.
    fn height(&self, tiles: &[&Tile], p: V3) -> (f64, f64) {
        let mut best = (0.0, 0.5);
        for t in tiles {
            let (a, b) = self.on(t, p);
            // Each tile starts under the ones ahead of it and rises to its tip.
            let (from, to) = (-0.9, 0.85);
            let s = (a - from) / (to - from);
            if !(0.0..1.0).contains(&s) { continue; }
            let half = 0.85 * match self.cover.pattern {
                Pattern::Fur => (1.0 - s.powi(2)) * smooth(s * 6.0),
                _ => if s < 0.5 { 1.0 } else { (1.0 - ((s - 0.5) / 0.5).powi(2)).sqrt() },
            };
            let b = b.abs() / half.max(1e-9);
            if b >= 1.0 { continue; }
            let h = match self.cover.pattern {
                Pattern::Fur => 0.35 * t.luck + 0.3 * s + 0.35 * (1.0 - b * b),
                // A shallow dome with a lip that drops off within a tenth of the scale.
                _ => (0.25 + 0.6 * s + 0.15 * (1.0 - b * b)) * smooth((1.0 - b) / 0.1).max(0.35),
            };
            if h > best.0 { best = (h, t.luck); }
        }
        best
    }

    /// The same for creased skin near `spot`, a place on it with its normal and surface.
    fn wrinkle(&self, p: V3, spot: (V3, V3, u32), plates: &mut Vec<(f64, f64)>) -> (f64, f64) {
        // Bent a little, or the creases would be ruled lines.
        let q = scale(p, 1.6 / self.size);
        let bent = add(p, scale([0, 1, 2].map(|k| gb_clay::sculpt::noise(q, 71 + k)), 0.3 * self.size));
        // The nearest plate is about a tile away at most, and the last that counts under one more.
        plates.clear();
        plates.extend(self.near(bent, 2).filter(|t| self.same(t, spot.0, spot.1, spot.2)).map(|t| { let (a, b) = self.on(t, bent); (hypot2(a, b), t.luck) }));
        let (crease, luck) = crease(plates);
        let fine = gb_clay::sculpt::noise(scale(q, 4.0), 74);
        ((0.9 - 0.8 * crease + 0.08 * fine).clamp(0.0, 1.0), luck)
    }
}

/// How deep the crease is among plates, each given by how far away it is and its
/// luck, and the luck of the nearest. Every two plates near enough share a crease,
/// some deep and some hardly there, so that none stops short where three meet.
fn crease(plates: &mut Vec<(f64, f64)>) -> (f64, f64) {
    let Some(on) = plates.iter().copied().min_by(|a, b| a.0.total_cmp(&b.0)) else { return (0.0, 0.5) };
    plates.retain(|t| t.0 < on.0 + 0.8);
    let mut most = 0.0f64;
    for (i, a) in plates.iter().enumerate() {
        for b in &plates[..i] {
            let gap = a.0.max(b.0) - on.0;
            let deep = 0.15 + 0.85 * ((a.1 + b.1) * 5.0).fract();
            most = most.max(deep * (0.6 * (1.0 - smooth(gap / 0.16)) + 0.4 * (1.0 - smooth(gap / 0.8))));
        }
    }
    (most, on.1)
}

/// The same rest-space samples used by the texture bake. An asset can have
/// been scaled for export, but its pre-cage rest coordinates are recipe units.
struct SkinSamples<'a> { asset: &'a Asset, meters: f64, ground: f64 }

impl SkinSamples<'_> {
    fn spot(&self, v: usize) -> (V3, &str) {
        let p = scale(at(&self.asset.positions, v), 1.0 / self.meters);
        let p = self.asset.rests.get(v).map_or(p, |r| [r[0], r[1] + self.ground, r[2]]);
        ([p[0], p[1] - self.ground, p[2]], self.asset.region.get(v).map_or("body", |&r| &self.asset.regions[r as usize]))
    }

    fn weigh(&self, cover: &Cover) -> Vec<f32> {
        (0..self.asset.positions.len() / 3).into_par_iter().map(|v| {
            let (p, on) = self.spot(v);
            cover.weight(p, on) as f32
        }).collect()
    }

    /// Fit patches to the same area-weighted covered skin as the bake; the
    /// unpatched mean is retained for the bake's existing report.
    fn fitted_weights(&self, cover: &Cover, area: &[f64], all: f64) -> (Vec<f32>, f64) {
        let mut whole = cover.clone();
        let patches = whole.patches.take();
        let mut weight = self.weigh(&whole);
        let full = mean_weight(&weight, area, all);
        if let Some(mut p) = patches {
            p.fit(&(0..self.asset.positions.len() / 3).filter(|&v| weight[v] > 0.0)
                .map(|v| (self.spot(v).0, area[v] * weight[v] as f64)).collect::<Vec<_>>());
            whole.patches = Some(p);
            weight = self.weigh(&whole);
        }
        (weight, full)
    }
}

/// How much skin each vertex stands for, in the supplied geometry's units.
fn vertex_areas(asset: &Asset) -> Vec<f64> {
    let mut area = vec![0.0; asset.positions.len() / 3];
    for t in asset.indices.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|k| at(&asset.positions, t[k] as usize));
        for &v in t { area[v as usize] += len(cross(sub(b, a), sub(c, a))) / 6.0; }
    }
    area
}

fn mean_weight(w: &[f32], area: &[f64], all: f64) -> f64 {
    w.iter().zip(area).map(|(w, a)| *w as f64 * a).sum::<f64>() / all
}

/// Base color and roughness on rest vertices, using the same resolved masks,
/// order and fitted patches as the bake. Fine tiles, relief and AO are omitted.
pub fn preview_material(asset: &Asset) -> (Vec<f32>, Vec<f32>) {
    let covers = &asset.layout.material;
    let visible = |c: &Cover| c.color.is_some() || c.roughness.is_some();
    let skin = SkinSamples { asset, meters: 1.0, ground: asset.ground };
    let area = covers.iter().any(|c| visible(c) && c.patches.is_some()).then(|| vertex_areas(asset));
    let all = area.as_ref().map_or(1.0, |a| a.iter().sum::<f64>().max(1e-12));
    let mut colors: Vec<V3> = asset.colors.chunks_exact(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect();
    let mut roughness = vec![0.85_f64; asset.vertex_count()];
    for cover in covers.iter().filter(|c| visible(c)) {
        let target = cover.color.map(|c| c.map(linear));
        let weight = match (&cover.patches, &area) {
            (Some(_), Some(area)) => skin.fitted_weights(cover, area, all).0,
            _ => skin.weigh(cover),
        };
        colors.par_iter_mut().zip(roughness.par_iter_mut()).zip(weight.par_iter()).for_each(|((color,r), &w)| {
            let show = (w as f64).clamp(0.0, 1.0);
            if show > 0.0 {
                if let Some(target) = target { blend_color(color, target, show); }
                if let Some(target) = cover.roughness { *r += (target - *r) * show; }
            }
        });
    }
    (colors.into_iter().flatten().map(|c| c.min(1.0) as f32).collect(),
        roughness.into_iter().map(|r| r as f32).collect())
}

pub fn preview_colors(asset: &Asset) -> Vec<f32> {
    if !asset.layout.material.iter().any(|c| c.color.is_some()) { return asset.colors.clone(); }
    preview_material(asset).0
}

impl<'a> Coat<'a> {
    /// `meters` per recipe unit, and the recipe-space height of the lowest point.
    pub fn new(asset: &'a Asset, surface: &'a [u32], bones: usize, meters: f64, ground: f64) -> Result<Option<Self>> {
        let covers = &asset.layout.material;
        if covers.is_empty() { return Ok(None); }
        let start = std::time::Instant::now();
        let flow = if covers.iter().any(|c| c.pattern.tiled() && c.flow.is_none()) { vertex_flow(asset, bones) } else { vec![[0.0; 3]; asset.positions.len() / 3] };
        let n = asset.positions.len() / 3;
        let skin = SkinSamples { asset, meters, ground };
        let area = vertex_areas(asset);
        let all = area.iter().sum::<f64>().max(1e-12);
        let mut rows: Vec<Value> = vec![];
        let mut layers = vec![];
        for (i, cover) in covers.iter().enumerate() {
            let (weight, full) = skin.fitted_weights(cover, &area, all);
            let mean = |w: &[f32]| mean_weight(w, &area, all);
            let round = |x: f64| (x * 1000.0).round() / 1000.0;
            let mut row = json!({"name": cover.name, "covers": round(weight.iter().filter(|w| **w > 0.0).count() as f64 / n.max(1) as f64), "shows": round(mean(&weight))});
            if cover.patches.is_some() { row["patchShare"] = json!(round(mean(&weight) / full.max(1e-12))); }
            let (size, length) = (cover.size * meters, cover.length * meters);
            let mut layer = Layer { cover, weight, size, length, depth: cover.depth * meters, cell: size.max(length).max(1e-9), tiles: vec![], grid: HashMap::new() };
            if cover.pattern.tiled() { layer.spread(asset, &flow, surface, i as u64 + 1)?; row["tiles"] = json!(layer.tiles.len()); }
            rows.push(row);
            layers.push(layer);
        }
        Ok(Some(Coat { layers, surface, report: json!({"layers": rows, "ms": start.elapsed().as_millis() as u64}) }))
    }

    /// Exact resolved shader inputs, after fresh mask fitting and tile placement.
    /// The caller length-frames every byte slice. No opaque mask closures are used.
    pub fn bake_identity(&self, mut put: impl FnMut(&[u8])) {
        put(&(self.layers.len() as u64).to_le_bytes());
        put(&self.surface.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>());
        for l in &self.layers {
            put(&l.weight.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>());
            let c=l.cover;
            put(&[match c.pattern { Pattern::Tint=>0,Pattern::Plain=>1,Pattern::Scales=>2,Pattern::Fur=>3,Pattern::Wrinkles=>4 }]);
            for v in [c.color.map(|x|x.to_vec()),c.roughness.map(|x|vec![x]),c.ao_strength.map(|x|vec![x])] {
                put(&[u8::from(v.is_some())]);if let Some(v)=v {put(&v.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>());}
            }
            put(&[c.vary,l.size,l.length,l.depth,l.cell].iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>());
            let mut tiles=Vec::with_capacity(l.tiles.len()*108);
            for t in &l.tiles {
                tiles.extend([t.at,t.normal,t.along,t.across].iter().flatten().flat_map(|v|v.to_le_bytes()));
                tiles.extend(t.luck.to_le_bytes());tiles.extend(t.surface.to_le_bytes());
            }
            put(&tiles);
            let mut grid:Vec<_>=l.grid.iter().collect();grid.sort_by_key(|(k,_)|**k);
            put(&(grid.len() as u64).to_le_bytes());
            for (k,v) in grid {
                put(&k.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>());
                put(&v.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>());
            }
        }
    }

    /// Say which patterns are too fine for texels this wide, in the model's units.
    pub fn resolve(&mut self, texel: f64) {
        for (l, row) in self.layers.iter().zip(self.report["layers"].as_array_mut().unwrap()) {
            if l.cover.pattern.tiled() { row["texelsAcross"] = json!((l.size / texel * 10.0).round() / 10.0); }
        }
    }

    /// The stack at a point of the dense skin: on triangle `f` at weights `w`.
    /// `color` is linear, `openness` is the original baked AO sample (1 = open),
    /// and `step` is about a texel.
    pub fn shade(&self, p: V3, normal: V3, f: [u32; 3], w: V3, color: V3, roughness: f64, openness: f64, step: f64) -> Shade {
        let mut out = Shade { color, roughness, normal, openness };
        // Light and shade in the pattern on top, kept apart so that a tint takes them on.
        let mut light = 1.0;
        let (mut tiles, mut plates) = (vec![], vec![]);
        for l in &self.layers {
            let show = (0..3).map(|k| w[k] * l.weight[f[k] as usize] as f64).sum::<f64>().clamp(0.0, 1.0);
            if show <= 0.0 { continue; }
            if let Some(c) = l.cover.color { blend_color(&mut out.color, c.map(linear), show); }
            if let Some(r) = l.cover.roughness { out.roughness += (r - out.roughness) * show; }
            if let Some(a) = l.cover.ao_strength {
                // Receive less of the original AO, without changing the rays
                // or the surfaces which cast it. Omitted AO leaves the lower
                // layer alone; explicit 1 restores the original sample exactly.
                let target = if a == 1.0 { openness } else { 1.0 - (1.0 - openness) * a };
                out.openness += (target - out.openness) * show;
            }
            if l.cover.pattern == Pattern::Tint { continue; }
            let (mut shine, mut bump) = (1.0, [0.0; 3]);
            if l.cover.pattern.tiled() {
                let e = step.max(0.03 * l.size);
                let on = self.surface[f[0] as usize];
                let creased = l.cover.pattern == Pattern::Wrinkles;
                if !creased { l.close(p, normal, on, 1.01 * e, &mut tiles); }
                let mut height = |q: V3| if creased { l.wrinkle(q, (p, normal, on), &mut plates) } else { l.height(&tiles, q) };
                let (h, luck) = height(p);
                shine = (0.55 + 0.45 * smooth(h * 1.3)) * (1.0 + l.cover.vary * (2.0 * luck - 1.0));
                let a = norm(cross(normal, if normal[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
                let b = cross(normal, a);
                let mut slope = |d: V3| (height(add(p, scale(d, e))).0 - height(sub(p, scale(d, e))).0) * l.depth / (2.0 * e);
                bump = add(scale(a, slope(a)), scale(b, slope(b)));
            }
            light += (shine - light) * show;
            out.normal = norm(sub(add(scale(out.normal, 1.0 - show), scale(normal, show)), scale(bump, show)));
        }
        out.color = out.color.map(|c| (c * light).min(1.0));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview_asset(material: Value) -> Asset {
        let recipe = gb_core::Recipe(json!({
            "format":"globberator.recipe", "name":"material_preview",
            "spine":[{"id":"a","z":-0.5,"w":0.2,"h":0.2},
                     {"id":"b","z":0,"w":0.2,"h":0.2},
                     {"id":"c","z":0.5,"w":0.2,"h":0.2}],
            "body":{"part":"spine_body"}, "clay":{"voxel":0.04}, "material":material
        }));
        gb_rig::assemble(&recipe, &Default::default()).unwrap()
    }

    #[test]
    fn preview_preserves_base_colors_and_accumulates_layers_in_linear_order() {
        let mut asset = preview_asset(json!({}));
        assert_eq!(preview_colors(&asset), asset.colors);
        // Use the real assembled skin but authored layers from a tiny recipe.
        asset.layout.material = preview_asset(json!({"finish":{"roughness":0.2}})).layout.material;
        assert_eq!(preview_colors(&asset), asset.colors);
        asset.layout.material = preview_asset(json!({
            "base":{"color":[0.2,0.4,0.6]},
            "over":{"color":[0.8,0.1,0.3],"strength":0.5,"pattern":"plain"}
        })).layout.material;
        let original = asset.colors.clone();
        let colors = preview_colors(&asset);
        let expected = [0.2,0.4,0.6].map(linear);
        let over = [0.8,0.1,0.3].map(linear);
        let expected = [0,1,2].map(|k| (expected[k] + (over[k] - expected[k]) * 0.5) as f32);
        assert!(!colors.is_empty());
        assert!(colors.chunks_exact(3).all(|c| c == expected.as_slice()));
        assert_eq!(asset.colors, original);
        asset.layout.material.reverse();
        let reversed = preview_colors(&asset);
        assert!(reversed.chunks_exact(3).all(|c| c == [0.2,0.4,0.6].map(|x| linear(x) as f32).as_slice()));
    }

    #[test]
    fn preview_matches_baked_base_at_vertices_with_masks_patches_and_protection() {
        let mut asset = preview_asset(json!({
            "base":{"color":[0.18,0.36,0.74],"roughness":0.75},
            "guard":{"on":"body","color":[0.9,0.2,0.1],"roughness":0.2,"strength":0.8,
                "mask":{"sphere":[0,0,0]},"radius":1.0,"falloff":0.04,
                "protect":[{"mask":{"sphere":[0,0,0]},"radius":0.35,"band":0.04}]},
            "mark":{"on":"body","color":[0.15,0.85,0.2],"roughness":0.45,"strength":0.7,
                "patches":{"size":0.15,"share":0.4,"edge":0.1,"seed":11}}
        }));
        assert!(!asset.region.is_empty());
        // A vertex in a different region receives the unrestricted base only.
        let other = asset.regions.len() as u32;
        asset.regions.push("other_test_region".into());
        asset.region[0] = other;
        let (preview,roughness) = preview_material(&asset);
        assert_eq!(roughness[0],0.75);
        assert_eq!(&preview[..3], &[0.18,0.36,0.74].map(|x| linear(x) as f32));

        let surface = crate::bake::surfaces(&asset);
        let coat = Coat::new(&asset, &surface, asset.bones.len(), 1.0, asset.ground).unwrap().unwrap();
        assert_eq!(coat.layers[1].weight[0], 0.0);
        assert_eq!(coat.layers[2].weight[0], 0.0);
        // Protection removes some, but not all, of the guard layer.
        assert!(coat.layers[1].weight[1..].iter().any(|&w| w < 0.1));
        assert!(coat.layers[1].weight[1..].iter().any(|&w| w > 0.6));
        // Fitted noise produces both markings and unmarked skin.
        assert!(coat.layers[2].weight[1..].iter().any(|&w| w < 0.1));
        assert!(coat.layers[2].weight[1..].iter().any(|&w| w > 0.6));
        for i in 0..asset.vertex_count() {
            let actual = coat.shade(at(&asset.positions, i), at(&asset.normals, i), [i as u32;3],
                [1.0,0.0,0.0], at(&asset.colors, i), 0.85, 1.0, 0.01);
            assert_eq!(&preview[3*i..3*i+3], &actual.color.map(|x| x as f32));
            assert_eq!(roughness[i],actual.roughness as f32);
        }
    }

    #[test]
    fn preview_tiled_layers_keep_base_colors_without_constructing_tiles() {
        let mut asset = preview_asset(json!({"color":{"color":[0.3,0.6,0.9]}}));
        let expected = preview_colors(&asset);
        for pattern in ["scales", "fur", "wrinkles"] {
            // Deliberately tiny pattern: its export tile count would be
            // rejected; previewing its base color does not create any tiles.
            asset.layout.material = preview_asset(json!({
                "color":{"color":[0.3,0.6,0.9],"pattern":pattern,"size":0.0001}
            })).layout.material;
            assert_eq!(preview_colors(&asset), expected);
        }
    }

    #[test]
    fn preview_uses_pre_cage_rest_coordinates() {
        let mut asset = preview_asset(json!({
            "spot":{"color":[0.95,0.1,0.3],"mask":{"sphere":[0,0,0]},"radius":0.35,"falloff":0.04}
        }));
        let expected = preview_colors(&asset);
        assert_ne!(expected, asset.colors);
        assert!(expected.chunks_exact(3).zip(asset.colors.chunks_exact(3)).any(|(a,b)| a == b));
        // Simulate a cage shifting the skin: the retained rest positions still
        // locate the same markings, rather than letting them slide.
        asset.rests = (0..asset.vertex_count()).map(|v| {
            let p = at(&asset.positions, v);
            [p[0], p[1] - asset.ground, p[2]]
        }).collect();
        for p in asset.positions.chunks_exact_mut(3) { p[0] += 2.0; }
        assert_eq!(preview_colors(&asset), expected);
    }

    #[test]
    fn chances_are_even_and_repeat() {
        let all: Vec<f64> = (0..10_000).map(chance).collect();
        assert!((all.iter().sum::<f64>() / 1e4 - 0.5).abs() < 0.02 && all.iter().all(|x| (0.0..1.0).contains(x)));
        assert_eq!(all[7], chance(7));
    }

    /// Creases must not break off, however the plates are drawn out: each point
    /// has to find the same plates as a search of them all, and its height must
    /// run on from the point beside it.
    #[test]
    fn creases_run_on_across_drawn_out_plates() {
        for (size, length) in [(0.05, 0.0125), (0.05, 0.05), (0.02, 0.4)] {
            let cover = Cover { name: "hide".into(), on: vec![], masks: vec![], falloff: 0.0, protect: vec![], strength: 1.0, color: None, roughness: None, ao_strength: None, vary: 0.0,
                pattern: Pattern::Wrinkles, size, length, depth: 0.01, flow: None, patches: None };
            let (cell, up) = (f64::max(size, length), [0.0, 1.0, 0.0]);
            let mut l = Layer { cover: &cover, weight: vec![], size, length, depth: 0.01, cell, tiles: vec![], grid: HashMap::new() };
            let wide = 14.0 * cell;
            for i in 0..(14.0 * wide * wide / (size * length)) as u64 {
                let p = [wide * chance(3 * i), 0.0, wide * chance(3 * i + 1)];
                if l.near(p, 1).any(|q| { let (a, b) = l.on(q, p); hypot2(a, b) < APART }) { continue; }
                let key = l.key(p);
                l.grid.entry(key).or_default().push(l.tiles.len() as u32);
                l.tiles.push(Tile { at: p, normal: up, along: [0.0, 0.0, 1.0], across: [1.0, 0.0, 0.0], luck: chance(3 * i + 2), surface: 0 });
            }
            let mut found = vec![];
            let small = size.min(length);
            for i in 0..1500u64 {
                let p = [wide * (0.4 + 0.2 * chance(9000 + 2 * i)), 0.0, wide * (0.4 + 0.2 * chance(9001 + 2 * i))];
                l.wrinkle(p, (p, up, 0), &mut found);
                let bent = add(p, scale([0, 1, 2].map(|k| gb_clay::sculpt::noise(scale(p, 1.6 / size), 71 + k)), 0.3 * size));
                let mut all: Vec<(f64, f64)> = l.tiles.iter().map(|t| { let (a, b) = l.on(t, bent); (hypot2(a, b), t.luck) }).collect();
                crease(&mut all);
                assert_eq!(found.len(), all.len(), "{size} {length}: plates missed at {p:?}");
            }
            // Walk over many plates in small steps, looking for a sudden jump.
            for i in 0..12u64 {
                let from = [wide * (0.2 + 0.015 * i as f64), 0.0, wide * 0.2];
                let mut last = None;
                for k in 0..4000 {
                    let on = 0.002 * small * k as f64;
                    let p = add(from, if i % 2 == 0 { [on, 0.0, 0.0] } else { [0.0, 0.0, on] });
                    let h = l.wrinkle(p, (p, up, 0), &mut found).0;
                    if let Some(was) = last { let by: f64 = h - was; assert!(by.abs() < 0.06, "{size} {length}: a break of {by} at {p:?}"); }
                    last = Some(h);
                }
            }
        }
    }
}
