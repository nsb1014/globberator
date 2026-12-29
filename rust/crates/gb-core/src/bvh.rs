//! Triangle BVH (binned SAH): nearest-hit, double-sided ray casts, the closest
//! point, how far a surface wraps around a point, and which faces meet a box.
use crate::math::*;

#[derive(Clone, Copy)]
struct Node { lo: [f32; 3], hi: [f32; 3], left: u32, count: u32 }

pub struct Bvh { nodes: Vec<Node>, tris: Vec<u32>, v: Vec<[f32; 3]>, idx: Vec<u32> }

pub struct Hit { pub t: f64, pub face: usize, pub point: V3 }

impl Bvh {
    pub fn new(positions: &[f32], indices: &[u32]) -> Self {
        let v: Vec<[f32; 3]> = positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect();
        let nt = indices.len() / 3;
        let mut tris: Vec<u32> = (0..nt as u32).collect();
        let cent: Vec<[f32; 3]> = (0..nt).map(|t| {
            let (a, b, c) = (v[indices[3 * t] as usize], v[indices[3 * t + 1] as usize], v[indices[3 * t + 2] as usize]);
            [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0]
        }).collect();
        let tb: Vec<([f32; 3], [f32; 3])> = (0..nt).map(|t| {
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for k in 0..3 { let p = v[indices[3 * t + k] as usize]; for a in 0..3 { lo[a] = lo[a].min(p[a]); hi[a] = hi[a].max(p[a]); } }
            (lo, hi)
        }).collect();
        let mut nodes = vec![Node { lo: [0.0; 3], hi: [0.0; 3], left: 0, count: nt as u32 }];
        let mut stack = vec![(0usize, 0usize, nt)];
        while let Some((ni, start, count)) = stack.pop() {
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            let mut clo = [f32::INFINITY; 3];
            let mut chi = [f32::NEG_INFINITY; 3];
            for &t in &tris[start..start + count] {
                let (a, b) = tb[t as usize];
                let c = cent[t as usize];
                for k in 0..3 { lo[k] = lo[k].min(a[k]); hi[k] = hi[k].max(b[k]); clo[k] = clo[k].min(c[k]); chi[k] = chi[k].max(c[k]); }
            }
            nodes[ni].lo = lo;
            nodes[ni].hi = hi;
            if count <= 4 { nodes[ni].left = start as u32; nodes[ni].count = count as u32; continue; }
            // Binned SAH split on the widest centroid axis.
            let axis = (0..3).max_by(|&a, &b| (chi[a] - clo[a]).partial_cmp(&(chi[b] - clo[b])).unwrap()).unwrap();
            let ext = chi[axis] - clo[axis];
            let mid = if ext <= 0.0 { start + count / 2 } else {
                const B: usize = 16;
                let bin = |t: u32| (((cent[t as usize][axis] - clo[axis]) / ext * B as f32) as usize).min(B - 1);
                let mut bc = [0usize; B];
                let mut bb = [([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]); B];
                for &t in &tris[start..start + count] {
                    let i = bin(t);
                    bc[i] += 1;
                    let (a, b) = tb[t as usize];
                    for k in 0..3 { bb[i].0[k] = bb[i].0[k].min(a[k]); bb[i].1[k] = bb[i].1[k].max(b[k]); }
                }
                let area = |lo: [f32; 3], hi: [f32; 3]| { let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]; if d[0] < 0.0 { 0.0 } else { d[0] * d[1] + d[1] * d[2] + d[2] * d[0] } };
                let (mut best, mut best_i) = (f32::INFINITY, B / 2);
                // Cumulative bounds/counts for all split candidates.
                let empty = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
                let merge = |a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3])| {
                    (std::array::from_fn(|k| a.0[k].min(b.0[k])), std::array::from_fn(|k| a.1[k].max(b.1[k])))
                };
                let (mut left, mut right) = ([empty; B + 1], [empty; B + 1]);
                let (mut lc, mut rc) = ([0usize; B + 1], [0usize; B + 1]);
                for i in 0..B { left[i + 1] = merge(left[i], bb[i]); lc[i + 1] = lc[i] + bc[i]; }
                for i in (0..B).rev() { right[i] = merge(bb[i], right[i + 1]); rc[i] = rc[i + 1] + bc[i]; }
                for s in 1..B {
                    let (l, r, nl, nr) = (left[s], right[s], lc[s], rc[s]);
                    if nl == 0 || nr == 0 { continue; }
                    let cost = area(l.0, l.1) * nl as f32 + area(r.0, r.1) * nr as f32;
                    if cost < best { best = cost; best_i = s; }
                }
                let slice = &mut tris[start..start + count];
                let mut i = 0;
                for j in 0..slice.len() { if bin(slice[j]) < best_i { slice.swap(i, j); i += 1; } }
                if i == 0 || i == count { start + count / 2 } else { start + i }
            };
            let l = nodes.len();
            nodes.push(Node { lo: [0.0; 3], hi: [0.0; 3], left: 0, count: 0 });
            nodes.push(Node { lo: [0.0; 3], hi: [0.0; 3], left: 0, count: 0 });
            nodes[ni].left = l as u32;
            nodes[ni].count = 0;
            stack.push((l, start, mid - start));
            stack.push((l + 1, mid, start + count - mid));
        }
        Bvh { nodes, tris, v, idx: indices.to_vec() }
    }

    /// The same faces after their corners moved. It keeps the branches and only
    /// fits the boxes, which is much quicker than starting over and as good while
    /// faces that were together stay together, as they do on posed skin.
    pub fn moved(&self, positions: &[f32]) -> Self {
        let v: Vec<[f32; 3]> = positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect();
        let mut nodes = self.nodes.clone();
        // Children always come after their parent.
        for i in (0..if self.tris.is_empty() { 0 } else { nodes.len() }).rev() {
            let n = nodes[i];
            let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
            let mut fit = |l: [f32; 3], h: [f32; 3]| for k in 0..3 { lo[k] = lo[k].min(l[k]); hi[k] = hi[k].max(h[k]); };
            if n.count == 0 { for c in [n.left as usize, n.left as usize + 1] { fit(nodes[c].lo, nodes[c].hi); } }
            else { for &t in &self.tris[n.left as usize..(n.left + n.count) as usize] { for q in self.face(t as usize) { fit(v[q as usize], v[q as usize]); } } }
            (nodes[i].lo, nodes[i].hi) = (lo, hi);
        }
        Bvh { nodes, tris: self.tris.clone(), v, idx: self.idx.clone() }
    }

    #[inline]
    fn slab(n: &Node, o: [f32; 3], inv: [f32; 3], tmax: f32) -> Option<f32> {
        let (mut t0, mut t1) = (0f32, tmax);
        for k in 0..3 {
            let (mut a, mut b) = ((n.lo[k] - o[k]) * inv[k], (n.hi[k] - o[k]) * inv[k]);
            if a > b { std::mem::swap(&mut a, &mut b); }
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 { return None; }
        }
        Some(t0)
    }

    /// Nearest hit with near <= t <= far, either face orientation.
    pub fn raycast(&self, origin: V3, dir: V3, near: f64, far: f64) -> Option<Hit> { self.raycast_on(origin, dir, near, far, |_| true) }

    /// The same, seeing only the faces `keep` allows.
    pub fn raycast_on(&self, origin: V3, dir: V3, near: f64, far: f64, keep: impl Fn(usize) -> bool) -> Option<Hit> {
        let o = origin.map(|x| x as f32);
        let d = norm(dir);
        let inv = d.map(|x| (1.0 / x) as f32);
        let mut best_t = far;
        let mut best: Option<usize> = None;
        let mut stack = [0u32; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let n = &self.nodes[stack[sp] as usize];
            if Self::slab(n, o, inv, best_t as f32 * 1.0001 + 1e-6).is_none() { continue; }
            if n.count > 0 {
                for &t in &self.tris[n.left as usize..(n.left + n.count) as usize] {
                    let t = t as usize;
                    let p = |k: usize| { let q = self.v[self.idx[3 * t + k] as usize]; [q[0] as f64, q[1] as f64, q[2] as f64] };
                    let (a, b, c) = (p(0), p(1), p(2));
                    let e1 = sub(b, a);
                    let e2 = sub(c, a);
                    let pv = cross(d, e2);
                    let det = dot(e1, pv);
                    if det.abs() < 1e-14 { continue; }
                    let id = 1.0 / det;
                    let tv = sub(origin, a);
                    let u = dot(tv, pv) * id;
                    if !(0.0..=1.0).contains(&u) { continue; }
                    let qv = cross(tv, e1);
                    let v = dot(d, qv) * id;
                    if v < 0.0 || u + v > 1.0 { continue; }
                    let tt = dot(e2, qv) * id;
                    if tt >= near && tt <= best_t && keep(t) { best_t = tt; best = Some(t); }
                }
            } else {
                let (l, r) = (n.left, n.left + 1);
                let dl = Self::slab(&self.nodes[l as usize], o, inv, best_t as f32 + 1e-6);
                let dr = Self::slab(&self.nodes[r as usize], o, inv, best_t as f32 + 1e-6);
                match (dl, dr) {
                    (Some(a), Some(b)) => { if a < b { stack[sp] = r; stack[sp + 1] = l; } else { stack[sp] = l; stack[sp + 1] = r; } sp += 2; }
                    (Some(_), None) => { stack[sp] = l; sp += 1; }
                    (None, Some(_)) => { stack[sp] = r; sp += 1; }
                    _ => {}
                }
            }
        }
        best.map(|f| Hit { t: best_t, face: f, point: add(origin, scale(d, best_t)) })
    }
    /// Transfer near a silhouette where neither normal ray hits. Search for an
    /// actual surface point within the same world-space cage; reject triangles
    /// facing >60 degrees away from the low normal, including opposite shells.
    pub fn closest_facing(&self, p: V3, normal: V3, radius: f64, keep: impl Fn(usize) -> bool) -> Option<Hit> {
        self.closest(p, radius, |face, cross_n| keep(face) && dot(cross_n, normal) >= 0.5 * len(cross_n))
    }

    /// The closest surface point less than `radius` away, on a face that `keep`
    /// allows, given the face and its unscaled normal. The lowest face wins a tie.
    pub fn closest(&self, p: V3, radius: f64, keep: impl Fn(usize, V3) -> bool) -> Option<Hit> {
        if self.tris.is_empty() { return None; }
        let mut limit = radius * radius;
        let mut best: Option<Hit> = None;
        let away = |i: usize| {
            let node = &self.nodes[i];
            (0..3).map(|k| ((node.lo[k] as f64) - p[k]).max(p[k] - (node.hi[k] as f64)).max(0.).powi(2)).sum::<f64>()
        };
        let mut stack = vec![(0usize, away(0))];
        while let Some((i, bound)) = stack.pop() {
            if bound > limit { continue; }
            let node = &self.nodes[i];
            if node.count == 0 {
                // The nearer child first, so that it rules out most of the other.
                let (l, r) = (node.left as usize, node.left as usize + 1);
                let (a, b) = (away(l), away(r));
                if a <= b { stack.extend([(r, b), (l, a)]); } else { stack.extend([(l, a), (r, b)]); }
                continue;
            }
            for &id in &self.tris[node.left as usize..(node.left+node.count) as usize] {
                let face = id as usize;
                let [a,b,c] = self.corners(face);
                let cross_n = cross(sub(b,a),sub(c,a));
                let n2 = dot(cross_n,cross_n);
                if n2 == 0. || !keep(face, cross_n) { continue; }
                // Project to the plane. The closest point is that projection
                // if it lies inside; otherwise it must lie on one of the edges.
                let projected = sub(p, scale(cross_n, dot(sub(p,a),cross_n)/n2));
                let edges = [(a,b),(b,c),(c,a)];
                let point = if edges.iter().all(|&(u,v)| dot(cross(sub(v,u),sub(projected,u)),cross_n) >= 0.) {
                    projected
                } else {
                    let on_segment = |(u,v)| {
                        let e = sub(v,u);
                        add(u,scale(e,(dot(sub(p,u),e)/dot(e,e)).clamp(0.,1.)))
                    };
                    let squared = |q| { let d = sub(q,p); dot(d,d) };
                    edges.map(on_segment).into_iter()
                        .min_by(|&a,&b| squared(a).total_cmp(&squared(b))).unwrap()
                };
                let delta = sub(point,p);
                let distance = dot(delta,delta);
                if distance < limit || (distance == limit && best.as_ref().is_none_or(|hit| face < hit.face)) {
                    limit = distance;
                    best = Some(Hit { t: distance.sqrt(), face, point });
                }
            }
        }
        best
    }

    /// Every face whose box comes within `apart` of the box `lo..hi`. `see` may
    /// lower `apart` as it goes.
    pub fn faces_near(&self, lo: V3, hi: V3, mut apart: f64, mut see: impl FnMut(usize, &mut f64)) {
        if self.tris.is_empty() { return; }
        let gap = |l: V3, h: V3| (0..3).map(|k| (l[k] - hi[k]).max(lo[k] - h[k]).max(0.0).powi(2)).sum::<f64>().sqrt();
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if gap(n.lo.map(f64::from), n.hi.map(f64::from)) > apart { continue; }
            if n.count == 0 { stack.extend([n.left as usize + 1, n.left as usize]); continue; }
            for &t in &self.tris[n.left as usize..(n.left + n.count) as usize] {
                let c = self.corners(t as usize);
                let (l, h) = ([0, 1, 2].map(|k| c[0][k].min(c[1][k]).min(c[2][k])), [0, 1, 2].map(|k| c[0][k].max(c[1][k]).max(c[2][k])));
                if gap(l, h) <= apart { see(t as usize, &mut apart); }
            }
        }
    }

    /// Every two faces of this surface whose boxes overlap, once each.
    pub fn overlaps(&self, mut see: impl FnMut(usize, usize)) {
        if self.tris.is_empty() { return; }
        let boxes: Vec<([f32; 3], [f32; 3])> = self.tris.iter().map(|&t| {
            let c = self.face(t as usize).map(|v| self.v[v as usize]);
            ([0, 1, 2].map(|k| c[0][k].min(c[1][k]).min(c[2][k])), [0, 1, 2].map(|k| c[0][k].max(c[1][k]).max(c[2][k])))
        }).collect();
        let meet = |a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3])| (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k]);
        let mut stack = vec![(0usize, 0usize)];
        while let Some((i, j)) = stack.pop() {
            let (a, b) = (&self.nodes[i], &self.nodes[j]);
            if i == j && a.count == 0 { let l = a.left as usize; stack.extend([(l, l), (l + 1, l + 1), (l, l + 1)]); continue; }
            if i != j && !meet((a.lo, a.hi), (b.lo, b.hi)) { continue; }
            match (a.count, b.count) {
                (0, 0) => { let (l, r) = (a.left as usize, b.left as usize); stack.extend([(l, r), (l, r + 1), (l + 1, r), (l + 1, r + 1)]); }
                (0, _) => { let l = a.left as usize; stack.extend([(l, j), (l + 1, j)]); }
                (_, 0) => { let r = b.left as usize; stack.extend([(i, r), (i, r + 1)]); }
                _ => for x in a.left..a.left + a.count { for y in if i == j { x + 1 } else { b.left }..b.left + b.count {
                    if meet(boxes[x as usize], boxes[y as usize]) { see(self.tris[x as usize] as usize, self.tris[y as usize] as usize); }
                } },
            }
        }
    }

    pub fn corners(&self, f: usize) -> [V3; 3] { self.face(f).map(|v| self.v[v as usize].map(f64::from)) }
    pub fn face(&self, f: usize) -> [u32; 3] { [self.idx[3 * f], self.idx[3 * f + 1], self.idx[3 * f + 2]] }
}

/// How far a surface wraps around a point, as a share of all the directions seen
/// from it: 1 inside a closed surface, 0 outside, and between them near a hole.
/// Far parts of the surface count as one flat piece each (Barill and others,
/// "Fast winding numbers for soups and clouds", 2018).
/// It goes with the tree it was made from.
pub struct Winding { far: Vec<(V3, V3, f64)> }

impl Winding {
    pub fn new(bvh: &Bvh) -> Self {
        if bvh.tris.is_empty() { return Winding { far: vec![] }; }
        // Children always come after their parent.
        let mut sum = vec![([0.0; 3], [0.0; 3], 0.0); bvh.nodes.len()];
        for i in (0..bvh.nodes.len()).rev() {
            let n = &bvh.nodes[i];
            let (mut area, mut middle, mut all) = ([0.0; 3], [0.0; 3], 0.0);
            let mut put = |a: V3, m: V3, w: f64| { area = add(area, a); middle = add(middle, m); all += w; };
            if n.count == 0 { for c in [n.left as usize, n.left as usize + 1] { let (a, m, w) = sum[c]; put(a, m, w); } }
            else { for &t in &bvh.tris[n.left as usize..(n.left + n.count) as usize] {
                let [a, b, c] = bvh.corners(t as usize);
                let half = scale(cross(sub(b, a), sub(c, a)), 0.5);
                put(half, scale(add(add(a, b), c), len(half) / 3.0), len(half));
            } }
            sum[i] = (area, middle, all);
        }
        let far = sum.iter().zip(&bvh.nodes).map(|(&(area, middle, all), n)| {
            let m = if all > 0.0 { scale(middle, 1.0 / all) } else { [0, 1, 2].map(|k| 0.5 * (n.lo[k] + n.hi[k]) as f64) };
            // The furthest corner of the box from its middle.
            let r = (0..3).map(|k| (m[k] - n.lo[k] as f64).max(n.hi[k] as f64 - m[k]).powi(2)).sum::<f64>().sqrt();
            (area, m, r)
        }).collect();
        Winding { far }
    }

    pub fn at(&self, bvh: &Bvh, p: V3) -> f64 {
        if bvh.tris.is_empty() { return 0.0; }
        let (mut sum, mut stack) = (0.0, vec![0usize]);
        while let Some(i) = stack.pop() {
            let (n, (area, m, r)) = (&bvh.nodes[i], self.far[i]);
            let d = sub(m, p);
            let l = len(d);
            // Far away next to its own size, so that what is lost is under a hundredth.
            if l > 3.0 * r { sum += dot(d, area) / (l * l * l); continue; }
            if n.count == 0 { stack.extend([n.left as usize + 1, n.left as usize]); continue; }
            for &t in &bvh.tris[n.left as usize..(n.left + n.count) as usize] {
                let [a, b, c] = bvh.corners(t as usize).map(|q| sub(q, p));
                let (la, lb, lc) = (len(a), len(b), len(c));
                sum += 2.0 * dot(a, cross(b, c)).atan2(la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb);
            }
        }
        sum / (4.0 * std::f64::consts::PI)
    }
}

/// Whether an edge of either triangle goes through the face of the other.
pub fn cuts(t: &[V3; 3], u: &[V3; 3]) -> bool { through(t, u) || through(u, t) }

fn through(t: &[V3; 3], u: &[V3; 3]) -> bool {
    (0..3).any(|i| {
        let (p, d) = (t[i], sub(t[(i + 1) % 3], t[i]));
        let (e, f) = (sub(u[1], u[0]), sub(u[2], u[0]));
        let h = cross(d, f);
        let det = dot(e, h);
        if det == 0.0 { return false; }
        let s = sub(p, u[0]);
        let x = dot(s, h) / det;
        let q = cross(s, e);
        let (y, z) = (dot(d, q) / det, dot(f, q) / det);
        x >= 0.0 && y >= 0.0 && x + y <= 1.0 && (0.0..=1.0).contains(&z)
    })
}

/// The closest points of two line segments.
pub fn between_edges(a: [V3; 2], b: [V3; 2]) -> (V3, V3) {
    let (u, v, w) = (sub(a[1], a[0]), sub(b[1], b[0]), sub(a[0], b[0]));
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let d = uu * vv - uv * uv;
    // Parallel edges are as near anywhere along them.
    let mut s = if d > 1e-12 * uu * vv { ((uv * vw - vv * uw) / d).clamp(0.0, 1.0) } else { 0.0 };
    let mut t = if vv > 0.0 { (uv * s + vw) / vv } else { 0.0 };
    if !(0.0..=1.0).contains(&t) {
        t = t.clamp(0.0, 1.0);
        s = if uu > 0.0 { ((uv * t - uw) / uu).clamp(0.0, 1.0) } else { 0.0 };
    }
    (add(a[0], scale(u, s)), add(b[0], scale(v, t)))
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    #[test]
    fn silhouette_transfer_uses_real_triangle_point_inside_the_cage() {
        let bvh = Bvh::new(&[0.,0.,0., 1.,0.,0., 0.,1.,0.], &[0,1,2]);
        let p = [-0.02,0.3,0.01];
        let n = [0.,0.,1.];
        assert!(bvh.raycast(p,n,0.,0.1).is_none());
        assert!(bvh.raycast(p,scale(n,-1.),0.,0.1).is_none());
        let hit = bvh.closest_facing(p,n,0.1,|_| true).unwrap();
        assert_eq!(hit.face,0);
        assert!(bvh.closest_facing(p,n,0.1,|_| false).is_none());
        assert!(len(sub(hit.point,[0.,0.3,0.])) < 1e-12);
        assert!(bvh.closest_facing(p,n,0.01,|_| true).is_none());
        assert!(bvh.closest_facing(p,scale(n,-1.),0.1,|_| true).is_none());
    }

    /// Two balls of triangles, one in the other's way, as positions and indices.
    fn ball(n: usize, r: f64, at: V3) -> (Vec<f32>, Vec<u32>) {
        let (mut p, mut t) = (vec![], vec![]);
        for i in 0..=n { for j in 0..2 * n {
            let (a, b) = (std::f64::consts::PI * i as f64 / n as f64, std::f64::consts::PI * j as f64 / n as f64);
            p.extend(add(at, [r * a.sin() * b.cos(), r * a.cos(), r * a.sin() * b.sin()]).map(|x| x as f32));
        } }
        let id = |i: usize, j: usize| (i * 2 * n + j % (2 * n)) as u32;
        for i in 0..n { for j in 0..2 * n { t.extend([id(i, j), id(i, j + 1), id(i + 1, j), id(i, j + 1), id(i + 1, j + 1), id(i + 1, j)]); } }
        (p, t)
    }

    #[test]
    fn winding_and_closest_point_are_what_looking_at_every_face_gives() {
        let (p, t) = ball(16, 0.3, [0.1, 0.0, -0.05]);
        let bvh = Bvh::new(&p, &t);
        let wraps = Winding::new(&bvh);
        for i in 0..400 {
            let q = [(i as f64 * 0.7548).fract() - 0.5, (i as f64 * 0.5698).fract() - 0.5, (i as f64 * 0.3247).fract() - 0.5];
            let exact: f64 = (0..t.len() / 3).map(|f| {
                let [a, b, c] = bvh.corners(f).map(|x| sub(x, q));
                let (la, lb, lc) = (len(a), len(b), len(c));
                2.0 * dot(a, cross(b, c)).atan2(la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb)
            }).sum::<f64>() / (4.0 * std::f64::consts::PI);
            assert!((wraps.at(&bvh, q) - exact).abs() < 0.02, "{q:?}: {} {exact}", wraps.at(&bvh, q));
            let near = (0..t.len() / 3).filter_map(|f| bvh.closest(q, 9.0, |g, _| g == f)).map(|h| h.t).fold(f64::INFINITY, f64::min);
            assert_eq!(bvh.closest(q, 9.0, |_, _| true).unwrap().t, near);
        }
    }

    #[test]
    fn moved_faces_overlap_as_looking_at_every_two_says() {
        // Two balls apart, then one goes into the other.
        let (mut p, mut t) = ball(8, 0.5, [0.0; 3]);
        let n = (p.len() / 3) as u32;
        let (q, u) = ball(8, 0.5, [3.0, 0.0, 0.0]);
        p.extend(&q);
        t.extend(u.iter().map(|i| i + n));
        let rest = Bvh::new(&p, &t);
        for v in p[3 * n as usize..].chunks_exact_mut(3) { v[0] -= 2.4; v[1] += 0.1; }
        let (moved, fresh) = (rest.moved(&p), Bvh::new(&p, &t));
        let bounds = |f: usize| { let c = fresh.corners(f); ([0, 1, 2].map(|k| c[0][k].min(c[1][k]).min(c[2][k])), [0, 1, 2].map(|k| c[0][k].max(c[1][k]).max(c[2][k]))) };
        let mut want = vec![];
        for f in 0..t.len() / 3 { for g in f + 1..t.len() / 3 {
            let (a, b) = (bounds(f), bounds(g));
            if (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k]) { want.push((f, g)); }
        } }
        assert!(want.iter().any(|(f, g)| *f < u.len() / 3 && *g >= u.len() / 3), "they do meet");
        for tree in [&moved, &fresh] {
            let mut got = vec![];
            tree.overlaps(|f, g| got.push((f.min(g), f.max(g))));
            got.sort_unstable();
            assert_eq!(got, want);
        }
        for q in [[0.3, 0.1, 0.0], [0.9, 0.2, -0.4]] { assert_eq!(moved.closest(q, 9.0, |_, _| true).unwrap().t, fresh.closest(q, 9.0, |_, _| true).unwrap().t); }
        assert_eq!(Winding::new(&Bvh::new(&[], &[])).at(&Bvh::new(&[], &[]), [0.0; 3]), 0.0);
        Bvh::new(&[], &[]).moved(&[]).overlaps(|_, _| panic!("there is nothing"));
    }

    #[test]
    fn edges_meet_where_they_are_nearest() {
        let (p, q) = between_edges([[0., 0., 0.], [1., 0., 0.]], [[0.4, 0.2, -1.], [0.4, 0.2, 1.]]);
        assert!(len(sub(p, [0.4, 0., 0.])) < 1e-12 && len(sub(q, [0.4, 0.2, 0.])) < 1e-12);
        // Past both ends, and side by side.
        let (p, q) = between_edges([[0., 0., 0.], [1., 0., 0.]], [[2., 1., 0.], [3., 1., 0.]]);
        assert_eq!((p, q), ([1., 0., 0.], [2., 1., 0.]));
    }
}

#[cfg(test)]
mod split_parity {
    use super::*;
    fn legacy_new(positions: &[f32], indices: &[u32]) -> Bvh {
        let v: Vec<[f32; 3]> = positions.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect();
        let nt = indices.len() / 3;
        let mut tris: Vec<u32> = (0..nt as u32).collect();
        let cent: Vec<[f32; 3]> = (0..nt).map(|t| {
            let (a, b, c) = (v[indices[3 * t] as usize], v[indices[3 * t + 1] as usize], v[indices[3 * t + 2] as usize]);
            [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0]
        }).collect();
        let tb: Vec<([f32; 3], [f32; 3])> = (0..nt).map(|t| {
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for k in 0..3 { let p = v[indices[3 * t + k] as usize]; for a in 0..3 { lo[a] = lo[a].min(p[a]); hi[a] = hi[a].max(p[a]); } }
            (lo, hi)
        }).collect();
        let mut nodes = vec![Node { lo: [0.0; 3], hi: [0.0; 3], left: 0, count: nt as u32 }];
        let mut stack = vec![(0usize, 0usize, nt)];
        while let Some((ni, start, count)) = stack.pop() {
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            let mut clo = [f32::INFINITY; 3];
            let mut chi = [f32::NEG_INFINITY; 3];
            for &t in &tris[start..start + count] {
                let (a, b) = tb[t as usize];
                let c = cent[t as usize];
                for k in 0..3 { lo[k] = lo[k].min(a[k]); hi[k] = hi[k].max(b[k]); clo[k] = clo[k].min(c[k]); chi[k] = chi[k].max(c[k]); }
            }
            nodes[ni].lo = lo;
            nodes[ni].hi = hi;
            if count <= 4 { nodes[ni].left = start as u32; nodes[ni].count = count as u32; continue; }
            // Binned SAH split on the widest centroid axis.
            let axis = (0..3).max_by(|&a, &b| (chi[a] - clo[a]).partial_cmp(&(chi[b] - clo[b])).unwrap()).unwrap();
            let ext = chi[axis] - clo[axis];
            let mid = if ext <= 0.0 { start + count / 2 } else {
                const B: usize = 16;
                let bin = |t: u32| (((cent[t as usize][axis] - clo[axis]) / ext * B as f32) as usize).min(B - 1);
                let mut bc = [0usize; B];
                let mut bb = [([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]); B];
                for &t in &tris[start..start + count] {
                    let i = bin(t);
                    bc[i] += 1;
                    let (a, b) = tb[t as usize];
                    for k in 0..3 { bb[i].0[k] = bb[i].0[k].min(a[k]); bb[i].1[k] = bb[i].1[k].max(b[k]); }
                }
                let area = |lo: [f32; 3], hi: [f32; 3]| { let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]; if d[0] < 0.0 { 0.0 } else { d[0] * d[1] + d[1] * d[2] + d[2] * d[0] } };
                let (mut best, mut best_i) = (f32::INFINITY, B / 2);
                for s in 1..B {
                    let (mut l, mut r) = (([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]), ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]));
                    let (mut nl, mut nr) = (0, 0);
                    for i in 0..B {
                        let tgt = if i < s { nl += bc[i]; &mut l } else { nr += bc[i]; &mut r };
                        for k in 0..3 { tgt.0[k] = tgt.0[k].min(bb[i].0[k]); tgt.1[k] = tgt.1[k].max(bb[i].1[k]); }
                    }
                    if nl == 0 || nr == 0 { continue; }
                    let cost = area(l.0, l.1) * nl as f32 + area(r.0, r.1) * nr as f32;
                    if cost < best { best = cost; best_i = s; }
                }
                let slice = &mut tris[start..start + count];
                let mut i = 0;
                for j in 0..slice.len() { if bin(slice[j]) < best_i { slice.swap(i, j); i += 1; } }
                if i == 0 || i == count { start + count / 2 } else { start + i }
            };
            let l = nodes.len();
            nodes.push(Node { lo: [0.0; 3], hi: [0.0; 3], left: 0, count: 0 });
            nodes.push(Node { lo: [0.0; 3], hi: [0.0; 3], left: 0, count: 0 });
            nodes[ni].left = l as u32;
            nodes[ni].count = 0;
            stack.push((l, start, mid - start));
            stack.push((l + 1, mid, start + count - mid));
        }
        Bvh { nodes, tris, v, idx: indices.to_vec() }
    }


    #[test]
    fn prefix_split_preserves_tree_and_tie_queries() {
        for seed in 0..64 {
            let mut p = Vec::new(); let mut t = Vec::new();
            let mut random = (seed + 1) as u64;
            let mut next = || { random = random.wrapping_mul(6364136223846793005).wrapping_add(1); (((random >> 32) as u32 % 31) as f32 - 15.) / 3. };
            for k in 0..100u32 {
                let n = p.len() as u32 / 3;
                if k % 10 == 0 { p.extend([0., -0., 0., 1., 0., -0., 0., 1., -0.]); }
                else { for _ in 0..9 { p.push(next()); } }
                t.extend([n,n+1,n+2]);
            }
            let a=legacy_new(&p,&t); let b=Bvh::new(&p,&t);
            assert_eq!(a.tris,b.tris); assert_eq!(a.nodes.len(),b.nodes.len());
            for (a,b) in a.nodes.iter().zip(&b.nodes) {
                assert_eq!((a.left,a.count),(b.left,b.count));
                assert_eq!(a.lo.map(f32::to_bits),b.lo.map(f32::to_bits));
                assert_eq!(a.hi.map(f32::to_bits),b.hi.map(f32::to_bits));
            }
            for x in [0.0,0.1,0.2,0.3,0.4] {
                let q=[x,x,1.0]; let d=[0.,0.,-1.];
                let hit=|b:&Bvh| b.raycast(q,d,0.,100.).map(|h|(h.face,h.t.to_bits()));
                assert_eq!(hit(&a),hit(&b));
            }
        }
    }
}
