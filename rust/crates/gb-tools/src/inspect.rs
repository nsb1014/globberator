//! Shared geometry and projected witness helpers for selected review views.
use gb_core::math::*;
use gb_render::{Camera, Image};

/// A ray can leave a local fold through a distant part of the same skin.
/// Include every corner of every triangle incident to each patch. A positive
/// axis gap proves separation at this frame. Overlapping boxes prove nothing.
pub(crate) fn patch_separation(
    positions: &[f32],
    indices: &[u32],
    owners: &[usize],
    bones: [usize; 2],
) -> Option<(&'static str, f64)> {
    let mut lo = [[f64::INFINITY; 3]; 2];
    let mut hi = [[f64::NEG_INFINITY; 3]; 2];
    for face in indices.chunks_exact(3) {
        for (i, &bone) in bones.iter().enumerate() {
            if !face.iter().any(|&v| owners[v as usize] == bone) {
                continue;
            }
            for &v in face {
                for axis in 0..3 {
                    let x = f64::from(positions[3 * v as usize + axis]);
                    if !x.is_finite() {
                        return None;
                    }
                    lo[i][axis] = lo[i][axis].min(x);
                    hi[i][axis] = hi[i][axis].max(x);
                }
            }
        }
    }
    ["x", "y", "z"]
        .into_iter()
        .enumerate()
        .map(|(a, name)| (name, (lo[0][a] - hi[1][a]).max(lo[1][a] - hi[0][a])))
        .filter(|(_, gap)| gap.is_finite() && *gap > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

// Match the perspective projection in gb_render::raster. Draw over any
// foreground skin so the measured point is visible even when fully buried.
pub(crate) fn ring(img: &mut Image, cam: &Camera, p: V3, highlight: [u8; 3]) {
    mark_radius(img,cam,p,highlight,10);
}

fn mark_radius(img: &mut Image, cam: &Camera, p: V3, highlight: [u8; 3], radius:i32) {
    let fwd = norm(sub(cam.target, cam.eye));
    let right = norm(cross(fwd, [0., 1., 0.]));
    let up = cross(right, fwd);
    let offset = sub(p, cam.eye);
    let size = img.h as f64 * 0.5 / (0.5 * cam.fov_deg.to_radians()).tan() / dot(offset, fwd);
    let x = (img.w as f64 * 0.5 + size * dot(offset, right)).round() as i32;
    let y = (img.h as f64 * 0.5 - size * dot(offset, up)).round() as i32;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let d2 = dx * dx + dy * dy;
            if ((radius-4).pow(2)..=radius.pow(2)).contains(&d2) {
                let color = if ((radius-3).pow(2)..=(radius-1).pow(2)).contains(&d2) {
                    highlight
                } else {
                    [30, 25, 20]
                };
                img.set((x + dx) as usize, (y + dy) as usize, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exit_attribution_requires_separated_whole_triangles() {
        let p = [
            0., 0., 0., 0., 1., 0., 1., 0., 1., 3., 0., 0., 3., 1., 0., 4., 0., 1.,
        ];
        let triangles = [0, 1, 2, 3, 4, 5];
        let owner = [0, 0, 2, 1, 1, 1];
        assert_eq!(
            patch_separation(&p, &triangles, &owner, [0, 1]),
            Some(("x", 2.0))
        );
        assert_eq!(
            patch_separation(&p, &triangles, &owner, [1, 0]),
            Some(("x", 2.0))
        );
        assert_eq!(patch_separation(&p, &triangles, &owner, [0, 3]), None);
        // A third bone owns this corner. Its triangle reaches the far patch.
        let mut touching = p;
        touching[6] = 3.;
        assert_eq!(
            patch_separation(&touching, &triangles, &owner, [0, 1]),
            None
        );
        assert_eq!(patch_separation(&p, &triangles, &owner, [0, 2]), None);
    }

    #[test]
    fn witness_ring_is_projected_at_the_measured_point() {
        let mut img=Image::new(100,100,[0,0,0]);
        let cam=Camera{eye:[0.,0.,3.],target:[0.;3],fov_deg:30.,near:0.01,far:20.};
        ring(&mut img,&cam,[0.;3],[255,241,95]);
        assert!(img.px.iter().filter(|&&p|p==[255,241,95]).count()>30);
        // The ring remains centred at the actual origin projection.
        assert_eq!(img.px[50*100+50],[0,0,0]);
        assert_eq!(img.px[50*100+58],[255,241,95]);
    }
}
