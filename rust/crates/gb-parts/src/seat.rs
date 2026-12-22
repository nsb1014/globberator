//! Seating a part on the clay: which way it faces on a surface.
use gb_core::math::*;

/// `surface` stands the part on the surface with z along the body, `face`
/// keeps its z up, `forward` points z out of the surface, and `native` keeps
/// the mount frame's own axes. `flush` is `surface` on the slope the clay
/// really has where it stands, not square to the bone or trunk beneath.
pub const ORIENTS: &[&str] = &["surface", "face", "forward", "native", "flush"];

/// Columns x, y, z with y along `y_dir` and z close to `z_hint`.
pub fn frame(y_dir: V3, z_hint: V3) -> [V3; 3] {
    let y = norm(y_dir);
    let mut z = sub(z_hint, scale(y, dot(z_hint, y)));
    if len(z) < 0.2 { z = sub([0.0, 1.0, 0.0], scale(y, y[1])); if len(z) < 0.2 { z = sub([1.0, 0.0, 0.0], scale(y, y[0])); } }
    let z = norm(z);
    [norm(cross(y, z)), y, z]
}

/// The part's axes for an orient mode, from the surface normal `n`, the body
/// tangent `t` and the mount frame `axes` (x lateral, y up, z forward).
pub fn basis(orient: &str, n: V3, t: V3, axes: [V3; 3]) -> [V3; 3] {
    let up = axes[1];
    match orient {
        "native" => axes,
        "forward" => {
            let mut vertical = sub(up, scale(n, dot(up, n)));
            if len(vertical) < 0.15 { vertical = if n[1] > 0.0 { scale(t, -1.0) } else { t }; }
            frame(vertical, n)
        }
        "face" => { let zh = sub(up, scale(n, dot(up, n))); frame(n, if len(zh) > 0.25 { up } else { t }) }
        _ => frame(n, t),
    }
}

/// A placed part's greatest extent.
pub fn span(part: &crate::PartOut) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut grow = |a: V3, b: V3| for k in 0..3 { lo[k] = lo[k].min(a[k]); hi[k] = hi[k].max(b[k]); };
    for p in part.primitives.iter().filter(|p| !p.subtract) { grow(p.bounds.min, p.bounds.max); }
    for v in part.meshes.iter().flat_map(|m| m.positions.chunks_exact(3)) { let v = [0, 1, 2].map(|k| v[k] as f64); grow(v, v); }
    (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max)
}
