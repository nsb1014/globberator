//! The skin as something to stand on or hold: the point of it nearest a place,
//! and where that point goes as the body bends, swells and turns.
use super::hold::{point, World};
use anyhow::{ensure, Result};
use gb_core::math::*;
use gb_rig::Asset;
use serde_json::Value;
use std::sync::Arc;

pub struct Skin {
    at: Vec<V3>,
    normal: Vec<V3>,
    on: Vec<[(usize, f64); 4]>,
    region: Vec<u32>,
    regions: Vec<String>,
    tris: Vec<[usize; 3]>,
    /// The middle of each triangle and how far its corners are from it.
    mid: Vec<(V3, f64)>,
    shapes: Vec<Vec<[f32; 3]>>,
    /// The triangles round each corner.
    round: Vec<Vec<usize>>,
}

/// A point on one triangle of the skin, as shares of its corners.
#[derive(Clone, Copy, Debug)]
pub struct Spot { pub corners: [(usize, f64); 3], pub place: V3, pub normal: V3 }

impl std::fmt::Debug for Skin {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Skin({} triangles)", self.tris.len()) }
}

/// The part of the skin that one hold may use.
#[derive(Clone)]
pub struct Patch { skin: Arc<Skin>, tris: Vec<usize>, pub gap: f64 }

impl Skin {
    /// The finished skin, when some clip holds onto it.
    pub fn of(asset: &Asset, motion: &Value) -> Option<Arc<Skin>> {
        let wanted = motion["clips"].as_object().into_iter().flatten().flat_map(|(_, c)| c["ops"].as_array().into_iter().flatten())
            .any(|o| o["op"] == "hold" && o["to"].as_str().is_some_and(|t| t == "skin" || t.starts_with("skin:")));
        if !wanted || asset.positions.is_empty() { return None; }
        let v3 = |a: &[f32]| -> Vec<V3> { a.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect() };
        let at = v3(&asset.positions);
        let tris: Vec<[usize; 3]> = asset.indices.chunks_exact(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect();
        let mid = tris.iter().map(|t| {
            let c = scale(add(add(at[t[0]], at[t[1]]), at[t[2]]), 1. / 3.);
            (c, t.iter().map(|&k| len(sub(at[k], c))).fold(0., f64::max))
        }).collect();
        let mut round = vec![vec![]; at.len()];
        for (i, t) in tris.iter().enumerate() { for &v in t { round[v].push(i); } }
        Some(Arc::new(Skin {
            round,
            normal: v3(&asset.normals), mid, tris, region: asset.region.clone(), regions: asset.regions.clone(),
            on: (0..at.len()).map(|v| [0, 1, 2, 3].map(|k| (asset.skin_index[4 * v + k] as usize, asset.skin_weight[4 * v + k] as f64))).collect(),
            shapes: asset.shapes.iter().map(|s| s.moves.clone()).collect(), at,
        }))
    }
}

/// The point of a triangle nearest `p`, as shares of its corners.
fn nearest(p: V3, a: V3, b: V3, c: V3) -> [f64; 3] {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0. && d2 <= 0. { return [1., 0., 0.]; }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0. && d4 <= d3 { return [0., 1., 0.]; }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. { let u = d1 / (d1 - d3); return [1. - u, u, 0.]; }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0. && d5 <= d6 { return [0., 0., 1.]; }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. { let u = d2 / (d2 - d6); return [1. - u, 0., u]; }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && d4 - d3 >= 0. && d5 - d6 >= 0. { let u = (d4 - d3) / ((d4 - d3) + (d5 - d6)); return [0., 1. - u, u]; }
    let n = va + vb + vc;
    if n.abs() < 1e-30 { return [1., 0., 0.]; }
    [va / n, vb / n, vc / n]
}

impl Patch {
    /// `name` is a region, or empty for all of it. Skin that moves with any of
    /// `own` is left out, so nothing holds onto itself.
    pub fn new(skin: &Arc<Skin>, name: &str, own: &[usize], parents: &[Option<usize>], gap: f64,source:&str) -> Result<Patch> {
        let mine: Vec<bool> = (0..parents.len()).map(|b| std::iter::successors(Some(b), |&b| parents[b]).any(|b| own.contains(&b))).collect();
        let region = if name.is_empty() { None } else {
            Some(skin.regions.iter().position(|r| r == name).ok_or_else(||gb_core::diagnostic::Diagnostic::error("motion.holdUnknownSkin","hold",source,"unknown skin region",Some(serde_json::json!(format!("skin:{name}"))),serde_json::json!({"enum":skin.regions.iter().map(|s|format!("skin:{s}")).collect::<Vec<_>>() })))? as u32)
        };
        let tris: Vec<usize> = (0..skin.tris.len()).filter(|&t| skin.tris[t].iter().all(|&v| {
            region.is_none_or(|r| skin.region[v] == r) && !skin.on[v].iter().any(|&(b, w)| w > 0. && mine[b])
        })).collect();
        ensure!(!tris.is_empty(),gb_core::diagnostic::Diagnostic::error("motion.holdSelfSkin","hold",source,"target has no independently moving skin triangles",Some(serde_json::json!({"target":if name.is_empty(){"skin".to_string()}else{format!("skin:{name}")},"triangles":tris.len()})),serde_json::json!({"properties":{"triangles":{"minimum":1}}})));
        Ok(Patch { skin: skin.clone(), tris, gap })
    }

    fn spot(&self, t: usize, share: [f64; 3]) -> Spot {
        let v = self.skin.tris[t];
        let mix = |a: &[V3]| (0..3).fold([0.; 3], |s, k| add(s, scale(a[v[k]], share[k])));
        Spot { corners: [0, 1, 2].map(|k| (v[k], share[k])), place: mix(&self.skin.at), normal: norm(mix(&self.skin.normal)) }
    }

    /// A place by its corners.
    pub fn named(&self, corners: [(usize, f64); 3]) -> Spot {
        let mix = |a: &[V3]| corners.iter().fold([0.; 3], |s, (v, w)| add(s, scale(a[*v], *w)));
        Spot { corners, place: mix(&self.skin.at), normal: norm(mix(&self.skin.normal)) }
    }

    /// The point nearest `p` on the skin at rest.
    pub fn nearest(&self, p: V3) -> Spot {
        let (mut best, mut least) = ((self.tris[0], [1., 0., 0.]), f64::INFINITY);
        for &t in &self.tris {
            let (c, r) = self.skin.mid[t];
            let far = least + r;
            let d = sub(p, c);
            if dot(d, d) > far * far { continue; }
            let [a, b, c] = self.skin.tris[t].map(|v| self.skin.at[v]);
            let share = nearest(p, a, b, c);
            let d = len(sub(p, add(add(scale(a, share[0]), scale(b, share[1])), scale(c, share[2]))));
            if d < least { (best, least) = ((t, share), d); }
        }
        self.spot(best.0, best.1)
    }

    /// The point nearest `p` on the skin as posed.
    pub fn nearest_posed(&self, p: V3, at: &Posed) -> Spot {
        let mut there: Vec<Option<V3>> = vec![None; self.skin.at.len()];
        let (mut best, mut least) = ((self.tris[0], [1., 0., 0.]), f64::INFINITY);
        for &t in &self.tris {
            let [a, b, c] = self.skin.tris[t].map(|v| *there[v].get_or_insert_with(|| self.corner(v, at)));
            let share = nearest(p, a, b, c);
            let d = len(sub(p, add(add(scale(a, share[0]), scale(b, share[1])), scale(c, share[2]))));
            if d < least { (best, least) = ((t, share), d); }
        }
        self.spot(best.0, best.1)
    }

    /// The bones that move a point.
    pub fn rides(&self, s: &Spot) -> impl Iterator<Item = usize> + '_ {
        s.corners.into_iter().filter(|c| c.1 > 0.).flat_map(|c| self.skin.on[c.0]).filter(|o| o.1 > 0.).map(|o| o.0)
    }

    /// A corner where the pose puts it, with the clip's shapes on.
    fn corner(&self, v: usize, at: &Posed) -> V3 {
        let p = at.shapes.iter().fold(self.skin.at[v], |p, (s, w)| add(p, scale(self.skin.shapes[*s][v].map(|x| x as f64), *w)));
        let p = at.more.iter().fold(p, |p, (moves, w)| add(p, scale(moves[v].map(|x| x as f64), *w)));
        self.skin.on[v].iter().filter(|o| o.1 > 0.).fold([0.; 3], |q, &(b, w)| add(q, scale(point(&at.bones[b], sub(p, at.rest[b])), w)))
    }

    /// The way the skin faces at a point as posed, smooth from one triangle to
    /// the next. None where it is squeezed to nothing.
    fn facing(&self, s: &Spot, at: &Posed) -> Option<V3> {
        let mut there: Vec<(usize, V3)> = vec![];
        let mut out = [0.; 3];
        for (v, share) in s.corners.into_iter().filter(|c| c.1 > 0.) {
            let mut n = [0.; 3];
            for &t in &self.skin.round[v] {
                let [a, b, c] = self.skin.tris[t].map(|v| there.iter().find(|x| x.0 == v).map(|x| x.1).unwrap_or_else(|| { let p = self.corner(v, at); there.push((v, p)); p }));
                n = add(n, cross(sub(b, a), sub(c, a)));
            }
            if len(n) > 1e-12 { out = add(out, scale(norm(n), share)); }
        }
        (len(out) > 1e-3).then(|| norm(out))
    }

    /// Where a point is in a pose, `gap` out from the skin, and how it is turned
    /// from the way it faced where `from` was. False when the skin there is
    /// squeezed flat or turned inside out, so the bones say which way it faces.
    pub fn posed(&self, s: &Spot, from: &Spot, at: &Posed) -> (V3, Quat, bool) {
        let (mut place, mut turn) = ([0.; 3], [0.; 4]);
        for (v, share) in s.corners.into_iter().filter(|c| c.1 > 0.) {
            place = add(place, scale(self.corner(v, at), share));
            for &(b, w) in self.skin.on[v].iter().filter(|o| o.1 > 0.) {
                let w = w * share;
                let q = at.bones[b].1;
                let w = if (0..4).map(|i| q[i] * turn[i]).sum::<f64>() < 0. { -w } else { w };
                for i in 0..4 { turn[i] += w * q[i]; }
            }
        }
        let turn = quat_normalize(turn);
        let bones = quat_rotate(turn, s.normal);
        let real = self.facing(s, at).filter(|n| dot(*n, bones) > 0.);
        let out = real.unwrap_or(bones);
        // The bones say how it spins, and the skin itself how it tilts.
        let turn = quat_mul(quat_from_unit_vectors(bones, out), turn);
        (add(place, scale(out, self.gap)), quat_mul(turn, quat_from_unit_vectors(from.normal, s.normal)), real.is_some())
    }
}

/// Every bone's place in one pose, and how far on each shape is. `more` are shapes that aren't
/// known by a number: how far each moves the skin, and how far on it is.
pub struct Posed<'a> { pub bones: Vec<World>, pub rest: &'a [V3], pub shapes: Vec<(usize, f64)>, pub more: Vec<(&'a [[f32; 3]], f64)> }

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of skin on a slope, on one bone, and a shape that squeezes it to a line.
    fn square() -> Arc<Skin> {
        let at = vec![[0., 0., 0.], [1., 1., 0.], [1., 1., -1.], [0., 0., -1.]];
        let tris = vec![[0, 1, 2], [0, 2, 3]];
        let n = norm(cross([1., 1., 0.], [1., 1., -1.]));
        Arc::new(Skin { mid: tris.iter().map(|_| ([0.5, 0.5, -0.5], 1.)).collect(), normal: vec![n; 4], on: vec![[(0, 1.), (0, 0.), (0, 0.), (0, 0.)]; 4], region: vec![0; 4],
            regions: vec!["body".into()], round: vec![vec![0, 1], vec![0], vec![0, 1], vec![1]], tris, shapes: vec![at.iter().map(|p: &V3| [-p[0] as f32, -p[1] as f32, 0.]).collect()], at })
    }

    #[test]
    fn an_unevenly_scaled_patch_faces_the_way_its_triangles_do() {
        let patch = Patch::new(&square(), "", &[], &[None], 0.1,"/test").unwrap();
        let s = patch.nearest([0.5, 0.5, -0.4]);
        let q = quat_axis_angle(norm([1., 0.3, 0.2]), 0.7);
        let axes = [[3., 0., 0.], [0., 0.5, 0.], [0., 0., 1.]].map(|v| quat_rotate(q, v));
        let at = Posed { bones: vec![(axes, q, [0.2, 0., 0.])], rest: &[[0.; 3]], shapes: vec![], more: vec![] };
        let [a, b, c] = [0, 1, 2].map(|v| patch.corner(v, &at));
        let n = norm(cross(sub(b, a), sub(c, a)));
        let (p, turn, clear) = patch.posed(&s, &s, &at);
        assert!(clear && len(sub(quat_rotate(turn, s.normal), n)) < 1e-9);
        assert!((dot(sub(p, a), n) - 0.1).abs() < 1e-9);
        assert!(dot(n, quat_rotate(q, s.normal)) < 0.9, "the bone alone faces another way");
    }

    #[test]
    fn skin_squeezed_flat_has_no_clear_side() {
        let patch = Patch::new(&square(), "", &[], &[None], 0.1,"/test").unwrap();
        let s = patch.nearest([0.5, 0.5, -0.4]);
        let at = Posed { bones: vec![([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], QID, [0.; 3])], rest: &[[0.; 3]], shapes: vec![(0, 1.)], more: vec![] };
        let (_, turn, clear) = patch.posed(&s, &s, &at);
        assert!(!clear && len(sub(quat_rotate(turn, s.normal), s.normal)) < 1e-9);
    }
}
