//! Bakes the recipe's `material` layers. A pattern is many small tiles set on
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
pub struct Shade { pub color: V3, pub roughness: f64, pub normal: V3 }

fn at(p: &[f32], i: usize) -> V3 { [p[3 * i] as f64, p[3 * i + 1] as f64, p[3 * i + 2] as f64] }
fn flat(v: V3, n: V3) -> V3 { sub(v, scale(n, dot(v, n))) }
fn linear(c: f64) -> f64 { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }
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

    fn near(&self, p: V3) -> impl Iterator<Item = &Tile> {
        let k = self.key(p);
        (0..27).filter_map(move |d| self.grid.get(&[k[0] + d % 3 - 1, k[1] + d / 3 % 3 - 1, k[2] + d / 9 - 1])).flatten().map(|&i| &self.tiles[i as usize])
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
        if want > MOST { bail!("material.{}: a size this small needs {:.0} tiles, over the {MOST:.0} it can have. Raise size or length, or cover less", self.cover.name, want); }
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
                if self.near(p).any(|q| { let (a, b) = self.on(q, p); hypot2(a, b) < APART && self.same(q, p, normal, on) }) { continue; }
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
        out.extend(self.near(p).filter(|t| {
            let (a, b) = self.on(t, p);
            // Creases lie halfway to the next plates, so those count too.
            if self.cover.pattern == Pattern::Wrinkles { return hypot2(a, b) < 1.9 && self.same(t, p, normal, surface); }
            a.abs() < 0.9 + margin / self.length && b.abs() < 0.85 + margin / self.size && self.same(t, p, normal, surface)
        }));
    }

    /// How high the pattern stands at a point, 0 to 1, and the luck of the tile on top.
    fn height(&self, tiles: &[&Tile], p: V3) -> (f64, f64) {
        if self.cover.pattern == Pattern::Wrinkles {
            // Bent a little, or the creases would be ruled lines.
            let q = scale(p, 1.6 / self.size);
            let p = add(p, scale([0, 1, 2].map(|k| gb_clay::sculpt::noise(q, 71 + k)), 0.3 * self.size));
            let away = |t: &Tile| { let (a, b) = self.on(t, p); hypot2(a, b) };
            let Some((near, on)) = tiles.iter().map(|t| (away(t), *t)).min_by(|a, b| a.0.total_cmp(&b.0)) else { return (0.0, 0.5) };
            // A crease between each two plates, some deep and some hardly there.
            let crease = tiles.iter().filter(|t| !std::ptr::eq(**t, on)).map(|t| {
                let gap = away(t) - near;
                let deep = 0.15 + 0.85 * ((on.luck + t.luck) * 5.0).fract();
                deep * (0.6 * (1.0 - smooth(gap / 0.16)) + 0.4 * (1.0 - smooth(gap / 0.8)))
            }).fold(0.0, f64::max);
            let fine = gb_clay::sculpt::noise(scale(q, 4.0), 74);
            return ((0.9 - 0.8 * crease + 0.08 * fine).clamp(0.0, 1.0), on.luck);
        }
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
}

impl<'a> Coat<'a> {
    /// `meters` per recipe unit, and the recipe-space height of the lowest point.
    pub fn new(asset: &'a Asset, surface: &'a [u32], bones: usize, meters: f64, ground: f64) -> Result<Option<Self>> {
        let covers = &asset.layout.material;
        if covers.is_empty() { return Ok(None); }
        let start = std::time::Instant::now();
        let flow = if covers.iter().any(|c| c.pattern.tiled() && c.flow.is_none()) { vertex_flow(asset, bones) } else { vec![[0.0; 3]; asset.positions.len() / 3] };
        let mut layers = vec![];
        for (i, cover) in covers.iter().enumerate() {
            let weight: Vec<f32> = (0..asset.positions.len() / 3).into_par_iter().map(|v| {
                let p = scale(at(&asset.positions, v), 1.0 / meters);
                // A cover is placed before any cage moves the skin.
                let p = asset.rests.get(v).map_or(p, |r| [r[0], r[1] + ground, r[2]]);
                cover.weight([p[0], p[1] - ground, p[2]], asset.region.get(v).map_or("body", |&r| &asset.regions[r as usize])) as f32
            }).collect();
            let (size, length) = (cover.size * meters, cover.length * meters);
            let mut layer = Layer { cover, weight, size, length, depth: cover.depth * meters, cell: size.max(length).max(1e-9), tiles: vec![], grid: HashMap::new() };
            if cover.pattern.tiled() { layer.spread(asset, &flow, surface, i as u64 + 1)?; }
            layers.push(layer);
        }
        let n = (asset.positions.len() / 3).max(1);
        let rows: Vec<Value> = layers.iter().map(|l| {
            let covered = l.weight.iter().filter(|w| **w > 0.0).count() as f64 / n as f64;
            let mut row = json!({"name": l.cover.name, "covers": (covered * 1000.0).round() / 1000.0});
            if l.cover.pattern.tiled() { row["tiles"] = json!(l.tiles.len()); }
            row
        }).collect();
        Ok(Some(Coat { layers, surface, report: json!({"layers": rows, "ms": start.elapsed().as_millis() as u64}) }))
    }

    /// Say which patterns are too fine for texels this wide, in the model's units.
    pub fn resolve(&mut self, texel: f64) {
        for (l, row) in self.layers.iter().zip(self.report["layers"].as_array_mut().unwrap()) {
            if l.cover.pattern.tiled() { row["texelsAcross"] = json!((l.size / texel * 10.0).round() / 10.0); }
        }
    }

    /// The stack at a point of the dense skin: on triangle `f` at weights `w`.
    /// `color` is linear, and `step` is about a texel.
    pub fn shade(&self, p: V3, normal: V3, f: [u32; 3], w: V3, color: V3, roughness: f64, step: f64) -> Shade {
        let mut out = Shade { color, roughness, normal };
        // Light and shade in the pattern on top, kept apart so that a tint takes them on.
        let mut light = 1.0;
        let mut tiles = vec![];
        for l in &self.layers {
            let show = (0..3).map(|k| w[k] * l.weight[f[k] as usize] as f64).sum::<f64>().clamp(0.0, 1.0);
            if show <= 0.0 { continue; }
            if let Some(c) = l.cover.color { for k in 0..3 { out.color[k] += (linear(c[k]) - out.color[k]) * show; } }
            if let Some(r) = l.cover.roughness { out.roughness += (r - out.roughness) * show; }
            if l.cover.pattern == Pattern::Tint { continue; }
            let (mut shine, mut bump) = (1.0, [0.0; 3]);
            if l.cover.pattern.tiled() {
                let e = step.max(0.03 * l.size);
                l.close(p, normal, self.surface[f[0] as usize], 1.01 * e, &mut tiles);
                let (h, luck) = l.height(&tiles, p);
                shine = (0.55 + 0.45 * smooth(h * 1.3)) * (1.0 + l.cover.vary * (2.0 * luck - 1.0));
                let a = norm(cross(normal, if normal[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
                let b = cross(normal, a);
                let slope = |d: V3| (l.height(&tiles, add(p, scale(d, e))).0 - l.height(&tiles, sub(p, scale(d, e))).0) * l.depth / (2.0 * e);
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

    #[test]
    fn chances_are_even_and_repeat() {
        let all: Vec<f64> = (0..10_000).map(chance).collect();
        assert!((all.iter().sum::<f64>() / 1e4 - 0.5).abs() < 0.02 && all.iter().all(|x| (0.0..1.0).contains(x)));
        assert_eq!(all[7], chance(7));
    }
}
