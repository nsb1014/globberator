//! `plate`: a thin leaf, scale or slab as its own closed surface.
//!
//! It grows along y from `center`, `width` across x and `thickness` along z.
//! `outline` is its width along the way, `bend` curls its length and `cup` its
//! width toward +z, both without stretching it.
use crate::mesh_shape::MeshShape;
use anyhow::{ensure, Result};
use gb_core::{json, math::*};
use serde_json::Value;

pub const PLATE_KEYS: &[&str] = &gb_core::recipe::PRIMS_PLATE_KEYS;
/// A blunt leaf: rows of `[along, share of the width]`.
const LEAF: [[f64; 2]; 6] = [[0.0, 0.35], [0.2, 0.8], [0.5, 1.0], [0.8, 0.8], [0.95, 0.4], [1.0, 0.0]];

/// Upper bound before generating rings or vertices. Each outline interval
/// adds ceil(delta*along) rings (at most along + interval count); each ring
/// pair emits 4*across triangles, and the ends add at most 4*across total.
/// Invalid segments/outlines are left for plate's precise field validation.
pub fn triangle_upper_bound(s: &Value) -> Option<usize> {
    let (along, across) = if s["segments"].is_null() { (8usize,4usize) } else {
        let seg=s["segments"].as_array()?;
        if seg.len()!=2 {return None}
        let read=|v:&Value| v.as_f64().filter(|n| n.fract()==0. && (1.0..=64.).contains(n)).map(|n|n as usize);
        (read(&seg[0])?,read(&seg[1])?)
    };
    let corners = if s["outline"].is_null() { LEAF.len() } else { s["outline"].as_array()?.len() };
    if corners<2 || across<2 {return None}
    // Saturation makes an impossible count fail the aggregate budget.
    Some(along.saturating_add(corners).saturating_mul(4).saturating_mul(across))
}

pub fn plate(s: &Value) -> Result<MeshShape> {
    let size = |k: &str| -> Result<f64> {
        let v = json::f(s, k, f64::NAN);
        ensure!(v.is_finite() && v > 0.0, "a plate needs a {k} above 0");
        Ok(v)
    };
    let (length, width) = (size("length")?, size("width")?);
    let thickness = if s["thickness"].is_null() { 0.06 * width } else { size("thickness")? };
    let angle = |k: &str, most: f64| -> Result<f64> {
        let v = if s[k].is_null() { 0.0 } else { json::f(s, k, f64::NAN) };
        ensure!(v.abs() <= most, "{k} must be an angle in degrees, up to {most}");
        Ok(v * D2R)
    };
    let (bend, cup) = (angle("bend", 360.0)?, angle("cup", 180.0)?);
    let outline: Vec<[f64; 2]> = if s["outline"].is_null() { LEAF.to_vec() } else {
        json::rows(&s["outline"]).iter().filter(|r| r.len() == 2).map(|r| [r[0], r[1]]).collect()
    };
    ensure!(outline.len() >= 2 && (s["outline"].is_null() || outline.len() == s["outline"].as_array().map_or(0, Vec::len))
        && outline[0][0] == 0.0 && outline[outline.len() - 1][0] == 1.0 && outline.windows(2).all(|w| w[1][0] > w[0][0])
        && outline.iter().all(|r| (0.0..=1.0).contains(&r[1])) && outline[1..outline.len() - 1].iter().all(|r| r[1] > 0.0) && outline.iter().any(|r| r[1] > 0.0),
        "outline must be rows of [along, share of the width] with along rising from 0 to 1 and shares from 0 to 1, where only an end can be 0");
    let seg = if s["segments"].is_null() { vec![8.0, 4.0] } else { json::nums(&s["segments"]) };
    ensure!(seg.len() == 2 && seg.iter().all(|n| n.fract() == 0.0 && (1.0..=64.0).contains(n)) && seg[1] >= 2.0, "segments must be [along, across], whole numbers up to 64 with at least 2 across");
    let (along, across) = (seg[0], seg[1] as usize);

    // Every corner of the outline gets a ring, and long stretches get more.
    let mut stations = vec![outline[0]];
    for w in outline.windows(2) {
        let n = ((w[1][0] - w[0][0]) * along - 1e-9).ceil().max(1.0);
        for k in 1..=n as usize { stations.push([0, 1].map(|c| lerp(w[0][c], w[1][c], k as f64 / n))); }
    }
    let mut m = MeshShape { verts: vec![], tris: vec![] };
    // A ring runs along the top from one edge to the other and back beneath.
    let around = 2 * across;
    let mut rings: Vec<Vec<u32>> = vec![];
    for [t, share] in stations {
        let turn = bend * t;
        let (y, z) = if bend.abs() < 1e-9 { (length * t, 0.0) } else { (length * turn.sin() / bend, length * (1.0 - turn.cos()) / bend) };
        let up = [0.0, -turn.sin(), turn.cos()];
        let first = m.verts.len() as u32;
        if share < 1e-9 { m.verts.push([0.0, y, z]); rings.push(vec![first; around]); continue; }
        for k in 0..around {
            let (j, face) = if k <= across { (k, 1.0) } else { (around - k, -1.0) };
            let v = 2.0 * j as f64 / across as f64 - 1.0;
            let a = 0.5 * cup * v * share;
            let (x, lift) = if cup.abs() < 1e-9 { (0.5 * width * share * v, 0.0) } else { (width / cup * a.sin(), width / cup * (1.0 - a.cos())) };
            let half = 0.5 * thickness * share * (1.0 - v * v).max(0.0).sqrt() * face;
            // The faces part along the cupped surface's own normal.
            let (x, h) = (x - half * a.sin(), lift + half * a.cos());
            m.verts.push([x, y + up[1] * h, z + up[2] * h]);
        }
        rings.push((0..around as u32).map(|k| first + k).collect());
    }
    let mut add = |a: u32, b: u32, c: u32| if a != b && b != c && c != a { m.tris.push([a, b, c]) };
    for r in rings.windows(2) {
        for k in 0..around {
            let n = (k + 1) % around;
            add(r[0][k], r[0][n], r[1][n]);
            add(r[0][k], r[1][n], r[1][k]);
        }
    }
    for (r, flip) in [(&rings[0], false), (&rings[rings.len() - 1], true)] {
        if r[0] == r[1] { continue; }
        for k in 0..across {
            let (a, b, c, d) = (r[k], r[k + 1], r[(around - k - 1) % around], r[(around - k) % around]);
            for [p, q, s] in [[a, c, b], [a, d, c]] { if flip { add(p, s, q) } else { add(p, q, s) } }
        }
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json as j;

    fn volume(m: &MeshShape) -> f64 { m.tris.iter().map(|t| { let [a, b, c] = t.map(|i| m.verts[i as usize]); dot(a, cross(b, c)) / 6.0 }).sum() }

    #[test]
    fn plates_are_closed_and_face_outward_however_they_are_shaped() {
        for s in [j!({"length": 1, "width": 0.4}), j!({"length": 1, "width": 0.4, "bend": 90, "cup": 60}), j!({"length": 1, "width": 0.4, "bend": -50, "cup": -170, "thickness": 0.05}),
            j!({"length": 0.2, "width": 0.4, "outline": [[0, 1], [1, 1]], "segments": [1, 2]}), j!({"length": 1, "width": 0.4, "outline": [[0, 0], [0.5, 1], [1, 0]]})] {
            let m = plate(&s).unwrap();
            m.validate().unwrap();
            assert!(m.tris.len() <= triangle_upper_bound(&s).unwrap());
            assert_eq!(m.open_edges(), 0, "{s}");
            assert!(volume(&m) > 0.0, "{s}");
        }
    }

    #[test]
    fn bending_and_cupping_keep_the_length_and_width() {
        let m = plate(&j!({"length": 2, "width": 1, "bend": 90, "cup": 90, "outline": [[0, 1], [1, 1]], "segments": [32, 32]})).unwrap();
        let ring = 64;
        let at = |r: usize, k: usize| m.verts[r * ring + k];
        let mid = |r: usize| scale(add(at(r, 16), at(r, 48)), 0.5);
        let along: f64 = (0..32).map(|r| len(sub(mid(r + 1), mid(r)))).sum();
        let across: f64 = (0..32).map(|k| { let c = |k: usize| scale(add(at(0, k), at(0, (64 - k) % 64)), 0.5); len(sub(c(k + 1), c(k))) }).sum();
        assert!((along - 2.0).abs() < 0.01 && (across - 1.0).abs() < 0.01, "{along} {across}");
        // It curls toward +z: a quarter turn ends as far up as along.
        let tip = mid(32);
        assert!((tip[1] - tip[2]).abs() < 0.02 && tip[2] > 1.2, "{tip:?}");
    }

    #[test]
    fn a_plate_that_makes_no_sense_is_refused() {
        for s in [j!({"length": 1}), j!({"length": 1, "width": -1}), j!({"length": 1, "width": 1, "thickness": 0}), j!({"length": 1, "width": 1, "outline": [[0, 1], [0.5, 1]]}),
            j!({"length": 1, "width": 1, "outline": [[0, 1], [0.5, 0], [1, 1]]}), j!({"length": 1, "width": 1, "segments": [8]}), j!({"length": 1, "width": 1, "bend": "x"})] {
            assert!(plate(&s).is_err(), "{s}");
        }
    }
}
