//! Fit already simplified lower tiers without changing source identity, skin
//! weights, chart wedges or topology. Inspired by Crater by Uverse
//! (https://github.com/UverseLabs/crater); implementation uses our own BVH.
//! LOD0 and its normal-map bake stay untouched.
use gb_core::{bvh::Bvh, math::*};
use rayon::prelude::*;

const PASSES: usize = 3;
const COS_LIMIT: f64 = 0.5; // 60 degrees from the original face
const SAMPLES: [V3; 3] = [
    [2. / 3., 1. / 6., 1. / 6.],
    [1. / 6., 2. / 3., 1. / 6.],
    [1. / 6., 1. / 6., 2. / 3.],
];

fn point(p: &[f32], i: usize) -> V3 {
    [p[3*i] as f64, p[3*i+1] as f64, p[3*i+2] as f64]
}
fn corners(p: &[f32], f: [usize; 3]) -> [V3; 3] { f.map(|i| point(p, i)) }
fn face_normal([a,b,c]: [V3; 3]) -> V3 { cross(sub(b,a),sub(c,a)) }
fn face_indices(f: &[u32]) -> [usize; 3] { [f[0] as usize, f[1] as usize, f[2] as usize] }
fn at(p: [V3; 3], b: V3) -> V3 {
    add(add(scale(p[0],b[0]), scale(p[1],b[1])), scale(p[2],b[2]))
}
fn bary([a,b,c]: [V3; 3], x: V3) -> Option<V3> {
    let (u,v,w) = (sub(b,a), sub(c,a), sub(x,a));
    let (aa,bb,cc) = (dot(u,u),dot(u,v),dot(v,v));
    let den = aa*cc-bb*bb;
    if den <= 1e-30 { return None; }
    let q = (cc*dot(u,w)-bb*dot(v,w))/den;
    let r = (aa*dot(v,w)-bb*dot(u,w))/den;
    let b = [1.-q-r,q,r].map(|x| x.clamp(0.,1.));
    let sum = b.iter().sum::<f64>();
    (sum > 0.).then(|| scale(b,1./sum))
}
fn face_with_shape(p: &[f32], f: [usize; 3], shape: Option<&[V3]>) -> V3 {
    let shape_at = |i| {
        let x = point(p,i);
        shape.map_or(x, |s| add(x,s[i]))
    };
    face_normal(f.map(shape_at))
}

struct Guard<'a> {
    indices: &'a [u32],
    shapes: Vec<Vec<V3>>,
    // Rest followed by each authored shape fully on. These contain no clips
    // or sampled mixes. For each pose compare against its own unfitted face.
    reference: Vec<Vec<V3>>,
}
impl<'a> Guard<'a> {
    fn new(p: &[f32], indices: &'a [u32], source: &[u32], shapes: &[&[[f32; 3]]]) -> Self {
        let shapes: Vec<Vec<V3>> = shapes.iter().map(|s| source.iter()
            .map(|&v| s[v as usize].map(|x| x as f64)).collect()).collect();
        let reference = std::iter::once(None).chain(shapes.iter().map(|s| Some(s.as_slice())))
            .map(|s| indices.chunks_exact(3).map(|f| face_with_shape(p,face_indices(f),s)).collect()).collect();
        Self { indices, shapes, reference }
    }
    fn bad(&self, current: &[f32], next: &[f32], bad: &mut [bool]) -> bool {
        let mut failed = false;
        for (s, reference) in std::iter::once(None).chain(self.shapes.iter().map(|s| Some(s.as_slice()))).zip(&self.reference) {
            for (face, &n0) in self.indices.chunks_exact(3).zip(reference) {
                let f = face_indices(face);
                let n2 = face_with_shape(next,f,s);
                let n1 = face_with_shape(current,f,s);
                let l0 = len(n0);
                let l2 = len(n2);
                let l1 = len(n1);
                // A pre-existing degenerate face has no normal to compare.
                // Nondegenerate reference faces must not collapse or turn.
                if !l2.is_finite()
                    || (l0 > 0. && (l2 < l0 * 1e-4 || dot(n0,n2) < COS_LIMIT*l0*l2))
                    || (l1 > 0. && dot(n1,n2) <= 0.) {
                    for i in f { bad[i] = true; }
                    failed = true;
                }
            }
        }
        failed
    }
    fn step(&self, p: &[f32], delta: &[V3], pinned: &[bool]) -> Vec<f32> {
        let mut amount: Vec<f64> = pinned.iter().map(|&x| if x { 0. } else { 1. }).collect();
        let mut next = vec![0.;p.len()];
        let mut bad = vec![false;amount.len()];
        for attempt in 0..12 {
            for (i, q) in next.chunks_exact_mut(3).enumerate() {
                if amount[i] == 0. {
                    q.copy_from_slice(&p[3*i..3*i+3]);
                } else {
                    let v = add(point(p,i),scale(delta[i],amount[i]));
                    q.copy_from_slice(&v.map(|x| x as f32));
                }
            }
            bad.fill(false);
            if !self.bad(p,&next,&mut bad) { return next; }
            for (a,b) in amount.iter_mut().zip(&bad) {
                if *b { *a = if attempt < 8 { *a * 0.5 } else { 0. }; }
            }
        }
        p.to_vec()
    }
}

pub(crate) struct Fit<'a> {
    dense: &'a [f32],
    weights: Vec<f64>,
    tree: Bvh,
    index_count: usize,
    floor: f64,
}
impl<'a> Fit<'a> {
    pub(crate) fn new(dense: &'a [f32], indices: &[u32]) -> Self {
        let mut weights = vec![0.;dense.len()/3];
        for face in indices.chunks_exact(3) {
            let f = face_indices(face);
            let w = len(face_normal(corners(dense,f)))/6.;
            for i in f { weights[i] += w; }
        }
        Self { dense, weights, tree: Bvh::new(dense,indices), index_count: indices.len(),
            floor: dense.chunks_exact(3).map(|p| p[1] as f64).fold(f64::INFINITY,f64::min) }
    }
    /// All wedges of a weld group move by one displacement. Do not merge
    /// distinct groups merely because their positions happen to coincide.
    pub(crate) fn lower(&self, positions: &mut [f32], indices: &[u32], group: &[u32],
                        source: &[u32], pinned: &[bool], soles: &[bool], shapes: &[&[[f32; 3]]]) {
        if indices.is_empty() || indices.len() >= self.index_count { return; }
        let mut group_to_local = vec![usize::MAX;group.iter().copied().max().unwrap_or(0) as usize+1];
        let mut map = Vec::with_capacity(group.len());
        let mut p = Vec::new();
        let mut dense_source = Vec::new();
        let mut locked = Vec::new();
        for (i,&g) in group.iter().enumerate() {
            let g = g as usize;
            if group_to_local[g] == usize::MAX {
                group_to_local[g] = dense_source.len();
                p.extend_from_slice(&positions[3*i..3*i+3]);
                dense_source.push(source[i]);
                locked.push(pinned[i]);
            } else {
                let j = group_to_local[g];
                // A malformed weld group must not change otherwise
                // independent vertices or silently switch shape identity.
                if dense_source[j] != source[i] || p[3*j..3*j+3] != positions[3*i..3*i+3] { return; }
                locked[j] |= pinned[i];
            }
            map.push(group_to_local[g]);
        }
        if locked.iter().all(|&v| v) { return; }
        let indices: Vec<u32> = indices.iter().map(|&i| map[i as usize] as u32).collect();
        let guard = Guard::new(&p,&indices,&dense_source,shapes);
        for _ in 0..PASSES {
            let tree = Bvh::new(&p,&indices);
            let mut sum = vec![[0.;3];locked.len()];
            let mut denom = vec![0.;locked.len()];
            let mut accumulate = |f: [usize; 3], b: V3, error: V3, w: f64| {
                for k in 0..3 {
                    let i = f[k];
                    if locked[i] { continue; }
                    sum[i] = add(sum[i],scale(error,w*b[k]));
                    denom[i] += w*b[k]*b[k];
                }
            };
            // Dense vertices represent the area of their incident triangles.
            // Their closest coarse triangle supplies the fitting residual.
            // Indexed parallel collections retain input order; sum in that
            // order so worker count and scheduling cannot round differently.
            let pulls: Vec<_> = self.weights.par_iter().enumerate().map(|(i,&w)| {
                if w <= 0. { return None; }
                let q = point(self.dense,i);
                let hit = tree.closest(q,f64::INFINITY,|_,_| true)?;
                let f = tree.face(hit.face).map(|i| i as usize);
                Some((f,bary(corners(&p,f),hit.point)?,sub(q,hit.point),w))
            }).collect();
            for (f,b,error,w) in pulls.into_iter().flatten() { accumulate(f,b,error,w); }
            // And sample the coarse surface towards the dense one, avoiding
            // the opposite-facing side of thin surfaces.
            let pulls: Vec<_> = indices.par_chunks_exact(3).map(|face| {
                let f = face_indices(face);
                let c = corners(&p,f);
                let n = face_normal(c);
                let w = len(n)/6.;
                if w <= 0. || f.iter().all(|&i| locked[i]) { return (f,w,[None;3]); }
                (f,w,SAMPLES.map(|b| {
                    let q = at(c,b);
                    self.tree.closest(q,f64::INFINITY,|_,other| dot(n,other)>0.).map(|hit| sub(hit.point,q))
                }))
            }).collect();
            for (f,w,errors) in pulls {
                for (b,error) in SAMPLES.into_iter().zip(errors) {
                    if let Some(error) = error { accumulate(f,b,error,w); }
                }
            }
            let delta: Vec<V3> = sum.iter().zip(&denom).zip(&dense_source).map(|((&s,&w),&v)| {
                let mut d = if w > 0. { scale(s,0.5/w) } else { [0.;3] };
                if soles.get(v as usize) == Some(&true) { d[1] = 0.; }
                d
            }).enumerate().map(|(i,mut d)| {
                // Nothing goes lower than the dense body, which may lie on the ground.
                d[1] = d[1].max(self.floor-p[3*i+1] as f64);
                d
            }).collect();
            p = guard.step(&p,&delta,&locked);
        }
        for (i,&j) in map.iter().enumerate() {
            positions[3*i..3*i+3].copy_from_slice(&p[3*j..3*j+3]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guard_checks_rest_and_each_full_shape_independently() {
        let p = [0.,0.,0., 1.,0.,0., 0.,1.,0.];
        let index = [0,1,2];
        let shape = [[0.,0.,0.],[0.,0.,0.],[0.,-0.9,0.]];
        let g = Guard::new(&p,&index,&[0,1,2],&[&shape]);
        let delta = [[0.;3],[0.;3],[0.,-0.5,0.]];
        let out = g.step(&p,&delta,&[true,true,false]);
        assert_eq!(&out[..6],&p[..6]);
        assert!(out[7] < p[7] && out[7] > 0.9);
        assert!(!g.bad(&p,&out,&mut [false;3]));
        // Without the shape, the same move passes rest exactly.
        assert_eq!(Guard::new(&p,&index,&[0,1,2],&[]).step(&p,&delta,&[true,true,false])[7],0.5);
    }

    #[test]
    fn fitting_pins_weld_groups_and_moves_seam_copies_together() {
        let dense = [0.,0.,0., 1.,0.,0., 1.,1.,0., 0.,1.,0., 0.5,0.5,0.4];
        let di = [0,1,4,1,2,4,2,3,4,3,0,4];
        let fitter = Fit::new(&dense,&di);
        let initial = [0.,0.,0., 1.,0.,0., 1.,1.,0., 0.,0.,0., 1.,1.,0., 0.,1.,0.];
        let mut p = initial;
        let ix = [0,1,2,3,4,5];
        let g = [0,1,2,0,2,3];
        let source = [0,1,2,0,2,3];
        let pinned = [true,false,false,false,false,false];
        fitter.lower(&mut p,&ix,&g,&source,&pinned,&[],&[]);
        assert_eq!(&p[..3],&initial[..3]);
        assert_eq!(&p[..3],&p[9..12]);
        assert_eq!(&p[6..9],&p[12..15]);
        assert_ne!(p,initial);
        // No clip input: identical selected geometry/locks repeat exactly.
        let mut again = initial;
        fitter.lower(&mut again,&ix,&g,&source,&pinned,&[],&[]);
        assert_eq!(again,p);
    }
}
