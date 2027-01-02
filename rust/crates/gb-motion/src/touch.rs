//! What two parts of the skin do to each other in one pose: how far apart they
//! are, or how deep one is in the other, and where on each.
//!
//! It works on any posed mesh, so the same measure serves a clip being made and
//! the file it is exported to. A place is a triangle and a share of each corner,
//! which stays the same place on the skin in every pose of that mesh.
//!
//! Skin near where two parts join always folds and presses there. That is their
//! seat, and it is measured apart. It is found along the skin, so a hand that
//! comes back to its own shoulder is not in its seat.
use gb_core::bvh::{between_edges, cuts, Bvh, Winding};
use gb_core::math::*;
use serde_json::{json,Value};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

/// A place on the skin: a triangle and a share of each of its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot { pub face: usize, pub share: V3 }

fn corners(p: &[f32], t: &[u32], f: usize) -> [V3; 3] { [0, 1, 2].map(|k| vertex(p, t[3 * f + k] as usize)) }
fn vertex(p: &[f32], v: usize) -> V3 { [0, 1, 2].map(|k| p[3 * v + k] as f64) }

/// Where a point of a triangle's plane is, as a share of each corner.
fn share([a, b, c]: [V3; 3], p: V3) -> V3 {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(p, a));
    let (uu, uv, vv, wu, wv) = (dot(u, u), dot(u, v), dot(v, v), dot(w, u), dot(w, v));
    let d = uu * vv - uv * uv;
    if d <= 1e-300 { return [1.0, 0.0, 0.0]; }
    let (y, z) = ((vv * wu - uv * wv) / d, (uu * wv - uv * wu) / d);
    [1.0 - y - z, y, z]
}

/// One mesh at rest. Vertices split along a texture seam are one place.
pub struct Mesh {
    pub rest: Vec<f32>,
    pub indices: Vec<u32>,
    /// The first vertex at each vertex's place.
    place: Vec<u32>,
    /// Each place's neighbours along the skin, and how far they are.
    next: Vec<Vec<(u32, f64)>>,
    /// The triangles around each place.
    around: Vec<Vec<u32>>,
    height: f64,
    tree: OnceLock<Bvh>,
}

impl Mesh {
    pub fn new(rest: Vec<f32>, indices: Vec<u32>) -> Mesh {
        let n = rest.len() / 3;
        let mut first: HashMap<[u32; 3], u32> = HashMap::new();
        let place: Vec<u32> = (0..n).map(|v| *first.entry([0, 1, 2].map(|k| rest[3 * v + k].to_bits())).or_insert(v as u32)).collect();
        let (mut next, mut around) = (vec![vec![]; n], vec![vec![]; n]);
        for (f, t) in indices.chunks_exact(3).enumerate() {
            let q = [0, 1, 2].map(|k| place[t[k] as usize]);
            for k in 0..3 {
                let (a, b) = (q[k], q[(k + 1) % 3]);
                if !around[a as usize].contains(&(f as u32)) { around[a as usize].push(f as u32); }
                if a == b { continue; }
                let l = len(sub(vertex(&rest, a as usize), vertex(&rest, b as usize)));
                for (a, b) in [(a, b), (b, a)] { if !next[a as usize].iter().any(|x: &(u32, f64)| x.0 == b) { next[a as usize].push((b, l)); } }
            }
        }
        let y = |f: fn(f64, f64) -> f64, from: f64| rest.chunks_exact(3).map(|p| p[1] as f64).fold(from, f);
        let height = (y(f64::max, f64::NEG_INFINITY) - y(f64::min, f64::INFINITY)).max(1e-9);
        Mesh { rest, indices, place, next, around, height, tree: Default::default() }
    }

    pub fn height(&self) -> f64 { self.height }

    /// Where a spot is, on this mesh in the pose `p`.
    pub fn at(&self, p: &[f32], s: Spot) -> V3 {
        let c = corners(p, &self.indices, s.face);
        add(add(scale(c[0], s.share[0]), scale(c[1], s.share[1])), scale(c[2], s.share[2]))
    }

    fn on(&self, face: usize, p: &[f32], at: V3) -> Spot { Spot { face, share: share(corners(p, &self.indices, face), at) } }

    /// Find the places within `far` along the skin of any of `from`.
    fn along(&self, from: impl Iterator<Item = u32>, far: f64, near: &mut Near) { self.search(from, far, near, |_, _| true, |_| false); }

    /// The same, but only by places that `worth` allows, given how far they are,
    /// and until `done` says so.
    fn search(&self, from: impl Iterator<Item = u32>, far: f64, near: &mut Near, worth: impl Fn(u32, f64) -> bool, mut done: impl FnMut(u32) -> bool) {
        near.clear(self.next.len());
        for v in from { near.set(v, 0.0); }
        while let Some(std::cmp::Reverse((d, v))) = near.heap.pop() {
            let d = f64::from_bits(d);
            if d > near.best[v as usize] { continue; }
            if done(v) { return; }
            for &(w, l) in &self.next[v as usize] { if d + l <= far && d + l < near.best[w as usize] && worth(w, d + l) { near.set(w, d + l); } }
        }
    }

    /// Which of the triangles `to` come within `far` of `f` along the skin.
    fn close_to(&self, f: u32, to: &[u32], far: f64, near: &mut Near) -> Vec<bool> {
        let ends: Vec<[u32; 3]> = to.iter().map(|g| self.own(*g)).collect();
        // No way along the skin is shorter than straight there.
        let spots: Vec<V3> = ends.iter().flatten().map(|v| vertex(&self.rest, *v as usize)).collect();
        let middle = scale(spots.iter().fold([0.0; 3], |m, q| add(m, *q)), 1.0 / spots.len().max(1) as f64);
        let round = spots.iter().map(|q| len(sub(*q, middle))).fold(0.0, f64::max);
        let mut found = vec![false; to.len()];
        let mut left = to.len();
        self.search(self.own(f).into_iter(), far, near, |w, d| d + len(sub(vertex(&self.rest, w as usize), middle)) - round <= far, |v| {
            for (e, is) in ends.iter().zip(&mut found) { if !*is && e.contains(&v) { *is = true; left -= 1; } }
            left == 0
        });
        found
    }

    fn own(&self, f: u32) -> [u32; 3] { [0, 1, 2].map(|k| self.place[self.indices[3 * f as usize + k] as usize]) }

    /// Whether no corners of two triangles are within `far` in a straight line at
    /// rest. Then they aren't along the skin either.
    fn far_at_rest(&self, f: u32, g: u32, far: f64) -> bool {
        let (c, d) = (corners(&self.rest, &self.indices, f as usize), corners(&self.rest, &self.indices, g as usize));
        c.iter().all(|p| d.iter().all(|q| len(sub(*p, *q)) > far))
    }
}

/// How far places are along the skin from where a search began. One is used again
/// and again, since a search touches few of a mesh's places.
#[derive(Default)]
struct Near {
    best: Vec<f64>,
    set: Vec<u32>,
    // Lengths as bits: they are never negative, so they sort the same.
    heap: BinaryHeap<std::cmp::Reverse<(u64, u32)>>,
}

impl Near {
    fn clear(&mut self, places: usize) {
        self.heap.clear();
        for v in self.set.drain(..) { self.best[v as usize] = f64::INFINITY; }
        self.best.resize(places, f64::INFINITY);
    }
    fn set(&mut self, v: u32, d: f64) {
        if self.best[v as usize].is_infinite() { self.set.push(v); }
        self.best[v as usize] = d;
        self.heap.push(std::cmp::Reverse((d.to_bits(), v)));
    }
    fn has(&self, v: u32) -> bool { self.best[v as usize].is_finite() }
}

/// The skin in one pose, with its normals. Every pair measured in it shares what
/// was found out about the pose, so measure all of them before going to the next.
pub struct Posed {
    pub p: Vec<f32>,
    pub n: Vec<f32>,
    all: OnceLock<Bvh>,
    wraps: OnceLock<Winding>,
    crossed: OnceLock<HashMap<u32, Vec<u32>>>,
    /// The tree of each part and the box around it, by the part's key.
    trees: Mutex<HashMap<u64, Arc<Bvh>>>,
    boxes: Mutex<HashMap<u64, (V3, V3)>>,
    winds: Mutex<HashMap<u64, Arc<Winding>>>,
}

impl Posed {
    pub fn new(p: Vec<f32>, n: Vec<f32>) -> Posed { Posed { p, n, all: Default::default(), wraps: Default::default(), crossed: Default::default(), trees: Default::default(), boxes: Default::default(), winds: Default::default() } }
    /// The same skin, and nothing that was worked out for it.
    pub fn bare(&self) -> Posed { Posed::new(self.p.clone(), self.n.clone()) }
    fn all(&self, mesh: &Mesh) -> &Bvh { self.all.get_or_init(|| mesh.tree.get_or_init(|| Bvh::new(&mesh.rest, &mesh.indices)).moved(&self.p)) }

    /// Find everything that goes through anything once, for many pairs to share.
    pub fn cross_all(&self, mesh: &Mesh) {
        self.crossed.get_or_init(|| {
            let tree = self.all(mesh);
            let mut out = vec![];
            tree.overlaps(|f, g| {
                let (f, g) = (f.min(g), f.max(g));
                let own = mesh.own(f as u32);
                if !mesh.own(g as u32).iter().any(|v| own.contains(v)) && cuts(&tree.corners(f), &tree.corners(g)) { out.push((f as u32, g as u32)); }
            });
            let mut by: HashMap<u32, Vec<u32>> = HashMap::new();
            for (f, g) in out { by.entry(f).or_default().push(g); by.entry(g).or_default().push(f); }
            by
        });
    }

    fn tree(&self, of: &Patch) -> Arc<Bvh> {
        if let Some(t) = self.trees.lock().unwrap().get(&of.key) { return t.clone(); }
        let t = Arc::new(of.tree.moved(&of.own(&self.p)));
        self.trees.lock().unwrap().entry(of.key).or_insert(t).clone()
    }

    fn winding(&self, of: &Patch, tree: &Bvh) -> Arc<Winding> {
        if let Some(w) = self.winds.lock().unwrap().get(&of.key) { return w.clone(); }
        let w = Arc::new(Winding::new(tree));
        self.winds.lock().unwrap().entry(of.key).or_insert(w).clone()
    }

    fn bounds(&self, of: &Patch) -> (V3, V3) {
        if let Some(b) = self.boxes.lock().unwrap().get(&of.key) { return *b; }
        let b = of.bounds(&self.p);
        self.boxes.lock().unwrap().insert(of.key, b);
        b
    }
}

fn box_of(c: &[V3; 3]) -> (V3, V3) { ([0, 1, 2].map(|k| c[0][k].min(c[1][k]).min(c[2][k])), [0, 1, 2].map(|k| c[0][k].max(c[1][k]).max(c[2][k]))) }

/// Some of a mesh's triangles.
pub struct Patch {
    faces: Vec<u32>,
    places: Vec<u32>,
    /// Says which triangles these are.
    key: u64,
    /// It has no inside, such as a web with one side.
    sheet: bool,
    /// The vertices it uses, and its tree at rest, which is of those alone.
    vertices: Vec<u32>,
    tree: Arc<Bvh>,
    /// The edges only one of its triangles has.
    rim: HashSet<(u32, u32)>,
    review_area: OnceLock<(f64, HashMap<u32, f64>)>,
}

impl Patch {
    pub fn new(mesh: &Mesh, on: &dyn Fn(usize) -> bool) -> Patch {
        let faces: Vec<u32> = (0..mesh.indices.len() / 3).filter(|&f| on(f)).map(|f| f as u32).collect();
        let mut edges: HashMap<(u32, u32), usize> = HashMap::new();
        let mut places = vec![];
        for &f in &faces {
            let q = [0, 1, 2].map(|k| mesh.place[mesh.indices[3 * f as usize + k] as usize]);
            places.extend(q);
            for k in 0..3 { let (a, b) = (q[k], q[(k + 1) % 3]); if a != b { *edges.entry((a.min(b), a.max(b))).or_default() += 1; } }
        }
        places.sort_unstable();
        places.dedup();
        let key = { let mut h = std::hash::DefaultHasher::new(); faces.hash(&mut h); h.finish() };
        let own: Vec<u32> = faces.iter().flat_map(|&f| [0, 1, 2].map(|k| mesh.indices[3 * f as usize + k])).collect();
        let mut vertices = own.clone();
        vertices.sort_unstable();
        vertices.dedup();
        let own: Vec<u32> = own.iter().map(|v| vertices.binary_search(v).unwrap() as u32).collect();
        let bvh = Bvh::new(&vertices.iter().flat_map(|&v| [0, 1, 2].map(|k| mesh.rest[3 * v as usize + k])).collect::<Vec<_>>(), &own);
        let mut out = Patch { faces, places, key, vertices, tree: Arc::new(bvh), sheet: false, rim: edges.into_iter().filter(|e| e.1 == 1).map(|e| e.0).collect(), review_area: OnceLock::new() };
        // Just under its skin, a surface with an inside is all around.
        let wraps = Winding::new(&out.tree);
        let mut under: Vec<f64> = out.faces.iter().step_by(out.faces.len().div_ceil(64).max(1)).filter_map(|&f| {
            let [a, b, c] = corners(&mesh.rest, &mesh.indices, f as usize);
            let n = cross(sub(b, a), sub(c, a));
            (len(n) > 0.0).then(|| wraps.at(&out.tree, sub(scale(add(add(a, b), c), 1.0 / 3.0), scale(norm(n), 1e-4 * mesh.height))))
        }).collect();
        under.sort_by(f64::total_cmp);
        out.sheet = under.get(under.len() / 2).is_some_and(|w| *w < 0.75);
        out
    }

    /// Its own vertices, out of those of the whole skin.
    fn own(&self, p: &[f32]) -> Vec<f32> { self.vertices.iter().flat_map(|&v| [0, 1, 2].map(|k| p[3 * v as usize + k])).collect() }

    fn bounds(&self, p: &[f32]) -> (V3, V3) {
        self.places.iter().map(|&v| vertex(p, v as usize)).fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(l, h), q| ([0, 1, 2].map(|k| l[k].min(q[k])), [0, 1, 2].map(|k| h[k].max(q[k]))))
    }

    /// Some of its places in a pose, to tell how far it goes to the next.
    pub fn some(&self, p: &[f32]) -> Vec<V3> { self.places.iter().step_by(self.places.len().div_ceil(128).max(1)).map(|&v| vertex(p, v as usize)).collect() }

    /// A triangle of this part at one of its places.
    fn face_at(&self, mesh: &Mesh, v: u32) -> u32 { *mesh.around[v as usize].iter().find(|f| self.has(**f)).unwrap() }

    fn has(&self, f: u32) -> bool { self.faces.binary_search(&f).is_ok() }
    // A shared face belongs to the second side, exactly as in the original
    // whole-mesh sides mask. A local tree alone cannot distinguish that case.
    fn closest_side(&self, tree: &Bvh, sides: &[u8], side: u8, q: V3) -> Option<gb_core::bvh::Hit> {
        tree.closest(q, f64::INFINITY, |f, _| sides[self.faces[f] as usize] == side)
    }
    fn review_area(&self, mesh: &Mesh) -> &(f64, HashMap<u32, f64>) {
        self.review_area.get_or_init(|| {
            let mut area = HashMap::new();
            let mut total = 0.;
            for &f in &self.faces {
                let [a,b,c] = corners(&mesh.rest, &mesh.indices, f as usize);
                let third = len(cross(sub(b,a),sub(c,a))) / 6.;
                total += 3. * third;
                for v in mesh.own(f) { *area.entry(v).or_insert(0.) += third; }
            }
            (total, area)
        })
    }
    pub fn is_empty(&self) -> bool { self.faces.is_empty() }
    pub fn triangles(&self) -> &[u32] { &self.faces }
}

// Parameter on an edge that intersects a triangle, using the same finite
// segment test as gb_core::bvh::cuts. Coplanar edges do not identify an inside.
fn rim_hit(a: V3, b: V3, t: [V3; 3]) -> Option<f64> {
    let (d, e, f) = (sub(b, a), sub(t[1], t[0]), sub(t[2], t[0]));
    let h = cross(d, f);
    let det = dot(e, h);
    if det == 0.0 { return None; }
    let s = sub(a, t[0]);
    let x = dot(s, h) / det;
    let q = cross(s, e);
    let (y, z) = (dot(d, q) / det, dot(f, q) / det);
    (x >= 0.0 && y >= 0.0 && x + y <= 1.0 && (0.0..=1.0).contains(&z)).then_some(z)
}

/// Actual intersection curves may cross several triangle pairs. Adjacent
/// segments meet at an endpoint; simply sharing a large triangle is not
/// enough (two distinct crossings can lie on the same coarse face).
fn crossing_regions(mesh: &Mesh, p: &[f32], crossed: &[(u32, u32)]) -> Option<Vec<usize>> {
    fn root(parents: &mut [usize], mut i: usize) -> usize {
        while parents[i] != i {
            parents[i] = parents[parents[i]];
            i = parents[i];
        }
        i
    }
    let eps = 1e-8 * mesh.height;
    let origin = corners(p,&mesh.indices,crossed.first()?.0 as usize)[0];
    let mut parents: Vec<usize> = (0..crossed.len()).collect();
    let mut nearby = HashMap::<[i64; 3], Vec<(V3, usize, usize)>>::new();
    let mut nodes = 0usize;
    let mut segments = HashSet::<(usize,usize)>::new();
    for (i, &(a, b)) in crossed.iter().enumerate() {
        let (a, b) = (corners(p, &mesh.indices, a as usize), corners(p, &mesh.indices, b as usize));
        let mut ends=vec![];
        for (a, b) in [(a, b), (b, a)] {
            for k in 0..3 {
                let (u, v) = (a[k], a[(k+1)%3]);
                let Some(t) = rim_hit(u, v, b) else { continue };
                let at = add(u, scale(sub(v,u),t));
                let grid = sub(at,origin).map(|x| (x / eps).floor());
                // Extremely disproportionate or malformed coordinates cannot
                // justify suppression. Do not collapse them into one hash cell.
                if grid.iter().any(|x| !x.is_finite() || x.abs()>=i64::MAX as f64) { return None; }
                let cell = grid.map(|x| x as i64);
                let mut matched = None;
                for x in -1i64..=1 { for y in -1i64..=1 { for z in -1i64..=1 {
                    let key = [cell[0].saturating_add(x),cell[1].saturating_add(y),cell[2].saturating_add(z)];
                    for &(q,j,node) in nearby.get(&key).into_iter().flatten() {
                        if len(sub(at,q)) <= eps {
                            if matched.is_some_and(|n|n!=node) { return None; }
                            let (a,b) = (root(&mut parents,i),root(&mut parents,j));
                            parents[a.max(b)] = a.min(b);
                            matched = Some(node);
                        }
                    }
                } } }
                let node=matched.unwrap_or_else(|| {
                    let k=nodes; nodes+=1; nearby.entry(cell).or_default().push((at,i,k)); k
                });
                if !ends.contains(&node) { ends.push(node); }
            }
        }
        match ends.as_slice() {
            [a,b] => { segments.insert(((*a).min(*b),(*a).max(*b))); },
            [_] => {}, // tangent: may touch another segment, never proves its own rim.
            _ => return None,
        }
    }
    // If curves meet in a branching junction, a rim connection is not proof
    // that a separate piercing is absent. Fall back to the old estimate.
    let mut degree=vec![0usize;nodes];
    for (a,b) in segments {
        degree[a]+=1; degree[b]+=1;
        if degree[a]>2 || degree[b]>2 { return None; }
    }
    Some((0..crossed.len()).map(|i| root(&mut parents,i)).collect())
}

/// Interior interval samples on the actual open rim, not just its corners.
/// Crossing pairs already exclude the join's seat. A tangent has no interior
/// interval; winding and positive distance below disambiguate it. Welded IDs
/// identify topology only: the interval parameter uses the actual posed face.
fn rim_intervals(mesh: &Mesh, p: &[f32], sheet: &Patch, side: usize, crossed: &[(u32, u32)]) -> Vec<(Spot, Vec<usize>)> {
    type Keys = Vec<(f64, Option<usize>)>;
    let mut edges = std::collections::BTreeMap::<(u32, u32), (u32, Keys)>::new();
    for (i, &(a, b)) in crossed.iter().enumerate() {
        let (f, g) = if side == 0 { (a, b) } else { (b, a) };
        let v = mesh.own(f);
        if v[0] == v[1] || v[0] == v[2] || v[1] == v[2] { continue; }
        let c = corners(p, &mesh.indices, f as usize);
        let t = corners(p, &mesh.indices, g as usize);
        for k in 0..3 {
            let (a, b) = (v[k], v[(k+1)%3]);
            let edge = (a.min(b), a.max(b));
            if !sheet.rim.contains(&edge) { continue; }
            if let Some(z) = rim_hit(c[k], c[(k+1)%3], t) {
                let z = if a < b { z } else { 1.0-z };
                edges.entry(edge).or_insert_with(|| (f, vec![(0.0,None),(1.0,None)])).1.push((z,Some(i)));
            }
        }
    }
    let mut samples = vec![];
    for ((a, b), (f, mut keys)) in edges {
        keys.sort_by(|a,b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut ends: Vec<(f64,Vec<usize>)> = vec![];
        for (t,i) in keys {
            if ends.last().is_none_or(|(prev,_)| (t-*prev).abs()>1e-12) { ends.push((t,vec![])); }
            if let Some(i) = i { ends.last_mut().unwrap().1.push(i); }
        }
        let v = mesh.own(f);
        for w in ends.windows(2) {
            let t = (w[0].0 + w[1].0) * 0.5;
            let here = Spot { face: f as usize, share: v.map(|v| if v == a { 1.0-t } else if v == b { t } else { 0.0 }) };
            samples.push((here,w[0].1.iter().chain(&w[1].1).copied().collect()));
        }
    }
    samples
}

/// Two parts of one skin that may meet, or one that may meet itself.
pub struct Pair {
    pub a: Arc<Patch>,
    /// None where a part is measured against itself.
    pub b: Option<Arc<Patch>>,
    /// Places in the seat of the join between them.
    seat: HashSet<u32>,
    /// Places on the join itself, and how far along the skin every place is from it.
    join: Vec<u32>,
    from_join: OnceLock<Vec<f64>>,
    /// Places of a piece that is set into the other, and how deep they were set.
    sunk: HashMap<u32, f64>,
    /// Where they share skin, or are one part: which side each triangle is on, 1
    /// or 2, else 0. Each has a hole where the other leaves it, so neither alone
    /// can say what is inside it.
    shared: Option<Vec<u8>>,
    /// How far the seat reaches along the skin.
    pub reach: f64,
    /// Whether they are joined, or one is set into the other.
    pub joined: bool,
    /// Whether two triangles that crossed are close along the skin, which no pose changes.
    close: Mutex<HashMap<(u32, u32), bool>>,
}

/// What two parts do in one pose.
#[derive(Clone, Debug)]
pub struct Reading {
    /// The smallest distance between them. None where one is in the other, or
    /// where they are joined and are near each other only beside their seat.
    pub gap: Option<f64>,
    /// How deep the deepest place of either is in the other, 0 if none is.
    pub depth: f64,
    /// Whether their surfaces pass through each other.
    pub crosses: bool,
    /// The place on each, where they are deepest or nearest.
    pub spots: Option<[Spot; 2]>,
    /// Those places in the pose.
    pub points: [V3; 2],
    /// The way the first has to go to come away from the second.
    pub out: V3,
    /// How many places of either are in the other.
    pub inside: usize,
    /// Largest share of either patch rest area at a qualifying depth in overlap review.
    pub affected_share: f64,
    /// When an overlap-review witness exceeds the applicable contact intention.
    pub touch_limit: Option<f64>,
    /// One is wholly in the other: 0 for the first, 1 for the second.
    pub within: Option<usize>,
    /// How deep they fold into each other in their seat, beyond the rest pose.
    pub seat: f64,
    /// Where that is, on each, and in the pose.
    pub fold: Option<([Spot; 2], [V3; 2])>,
    /// How deep they are in each other in their seat, all told.
    pub set: f64,
    /// Why the depth is only an estimate, if it is.
    pub doubt: Option<&'static str>,
}

/// A local depth actually sampled on the source skin, with the nearest
/// point on the receiving skin. Unlike the pair-wide sheet-through estimate,
/// this is a depth at these two specific barycentric locations.
#[derive(Clone, Copy, Debug)]
pub struct DepthSample {
    pub source: Spot,
    pub target: Spot,
    pub depth: f64,
    pub source_point: V3,
    pub target_point: V3,
    pub estimated: bool,
}

// A measured corner also belongs to other triangles of its own patch.
// Carry that same witness to each such face (never another patch); consumers
// still verify the actual posed barycentric point in case a rest seam split.
fn emit_depth(record: &mut dyn FnMut(DepthSample), mesh: &Mesh, patch: &Patch, v: Option<u32>, sample: DepthSample) {
    let Some(v)=v else { record(sample);return; };
    let mut emitted=false;
    for &face in &mesh.around[v as usize] {
        if !patch.has(face) { continue; }
        let Some(k)=(0..3).find(|&k|mesh.place[mesh.indices[3*face as usize+k] as usize]==v) else {continue};
        let mut share=[0.;3];share[k]=1.;
        record(DepthSample {source:Spot{face:face as usize,share},..sample});
        emitted=true;
    }
    if !emitted { record(sample); }
}

/// The places of each part that are in the other, in one pose.
pub struct Inside([Vec<(V3, Spot)>; 2]);

struct Best { depth: f64, spots: Option<[Spot; 2]>, points: [V3; 2], out: V3, wraps: f64, limit: Option<f64> }

/// A point on this particular pair, unchanged as the skin moves. Corners use
/// welded vertex identity; subtriangle samples use their exact grid address.
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum ReviewPoint { Corner(u32), Interior(usize, [u8; 3]) }

#[derive(Default)]
pub struct ReviewRest([HashSet<ReviewPoint>; 2]);

struct Review<'a> {
    floor: Option<f64>,
    rest: Option<&'a ReviewRest>,
    capture: Option<&'a std::cell::RefCell<ReviewRest>>,
    allowed: Option<&'a dyn Fn([Spot; 2]) -> Option<f64>>,
}

impl Review<'_> {
    /// Already buried at rest, so nothing about this pose can matter.
    fn known(&self, side: usize, v: Option<u32>, source: Spot) -> bool {
        let key = v.map_or_else(|| ReviewPoint::Interior(source.face, source.share.map(|x| (4. * x).round() as u8)), ReviewPoint::Corner);
        self.rest.is_some_and(|r| r.0[side].contains(&key))
    }
    // None means do not count this point: already buried at rest, or within
    // the declared contact. Some(None) is ordinary overlap, Some(Some(limit))
    // is overlap beyond an authored touch. Keep its own witness.
    fn point(&self, side: usize, v: Option<u32>, source: Spot, spots: [Spot; 2], depth: f64, enough: f64) -> Option<Option<f64>> {
        let key = v.map_or_else(|| ReviewPoint::Interior(source.face, source.share.map(|x| (4. * x).round() as u8)), ReviewPoint::Corner);
        if let Some(capture) = self.capture.filter(|_| depth > 1e-12) { capture.borrow_mut().0[side].insert(key); }
        if self.rest.is_some_and(|r| r.0[side].contains(&key)) { return None; }
        let limit = self.allowed.and_then(|f| f(spots));
        if limit.is_some_and(|n| depth <= n + enough) { return None; }
        Some(limit)
    }
}

// A violated declared contact merits review even when shallow. Otherwise
// prefer the deepest qualifying point, as motion touch already does.
fn worse(depth: f64, limit: Option<f64>, best: f64, best_limit: Option<f64>) -> bool {
    if limit.is_some() == best_limit.is_some() { depth > best } else { limit.is_some() }
}

const SHEET: &str = "one side is a sheet with no inside, so the depth is the lesser of how far the other reaches past each face";
const HOLE: &str = "the deepest place is beside a hole in the other part, where inside and outside are hard to tell apart";

impl Pair {
    /// The parts whose triangles `a` and `b` pick, or one part and itself.
    /// `reach` is how far their seat goes along the skin, else as far as the
    /// join is wide from its middle, or for one part 8% of the height. `set` says
    /// whether the parts two triangles belong to were built onto each other. Only
    /// then is an overlap at rest a seat. Else it is as wrong as in any pose.
    pub fn new(mesh: &Mesh, a: Arc<Patch>, b: Option<Arc<Patch>>, reach: Option<f64>, set: &dyn Fn(u32, u32) -> bool) -> Pair {
        let sides = |a: &Patch, b: Option<&Patch>| { let mut s = vec![0; mesh.indices.len() / 3]; for (p, k) in [(Some(a), 1), (b, 2)] { for &f in p.iter().flat_map(|p| &p.faces) { s[f as usize] = k; } } s };
        let Some(b) = b else { return Pair { shared: Some(sides(&a, None)), a, b: None, seat: HashSet::new(), sunk: HashMap::new(), reach: reach.unwrap_or(0.08 * mesh.height), joined: true, join: vec![], from_join: Default::default(), close: Default::default() } };
        let mine: HashSet<u32> = a.places.iter().copied().collect();
        let mut seam: HashSet<u32> = b.places.iter().copied().filter(|v| mine.contains(v)).collect();
        // A piece set into another shares no skin with it. Its seat starts from what is sunk.
        let mut pair = Pair { shared: (!seam.is_empty()).then(|| sides(&a, Some(&b))), a, b: Some(b), seat: HashSet::new(), sunk: HashMap::new(), reach: 0.0, joined: false, join: vec![], from_join: Default::default(), close: Default::default() };
        let (ta, tb) = (pair.a.tree.clone(), pair.b.as_ref().unwrap().tree.clone());
        for (from, to, tree) in [(&pair.a, pair.b.as_ref().unwrap(), &tb), (pair.b.as_ref().unwrap(), &pair.a, &ta)] {
            if to.sheet { continue; }
            let wraps = Winding::new(tree);
            let (lo, hi) = to.bounds(&mesh.rest);
            pair.sunk.extend(from.places.iter().copied().filter(|v| !seam.contains(v)).filter_map(|v| {
                let p = vertex(&mesh.rest, v as usize);
                if !((0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]) && wraps.at(tree, p) > 0.5) { return None; }
                let h = tree.closest(p, f64::INFINITY, |_, _| true)?;
                set(from.face_at(mesh, v), to.faces[h.face]).then_some((v, h.t))
            }));
        }
        for (f, g) in crossings(mesh, &pair.a, &ta, pair.b.as_ref().unwrap(), &tb) {
            if !set(f, g) { continue; }
            for v in mesh.own(f).into_iter().chain(mesh.own(g)).filter(|v| !seam.contains(v)) { pair.sunk.entry(v).or_insert(0.0); }
        }
        seam.extend(pair.sunk.keys().copied());
        pair.joined = !seam.is_empty();
        pair.join = seam.iter().copied().collect();
        pair.join.sort_unstable();
        // Each join has a seat of its own size.
        let mut left: std::collections::BTreeSet<u32> = seam.iter().copied().collect();
        let mut near = Near::default();
        while let Some(&start) = left.iter().next() {
            let (mut ring, mut todo) = (vec![], vec![start]);
            left.remove(&start);
            while let Some(v) = todo.pop() {
                ring.push(v);
                for (w, _) in &mesh.next[v as usize] { if left.remove(w) { todo.push(*w); } }
            }
            let far = reach.unwrap_or_else(|| half_width(&ring.iter().map(|&v| vertex(&mesh.rest, v as usize)).collect::<Vec<_>>()));
            pair.reach = pair.reach.max(far);
            mesh.along(ring.into_iter(), far, &mut near);
            pair.seat.extend(near.set.iter().copied());
        }
        pair
    }

    /// Whether the two are one piece of skin, or one part.
    pub fn one_skin(&self) -> bool { self.shared.is_some() }

    pub fn other(&self) -> &Patch { self.b.as_deref().unwrap_or(&self.a) }

    fn seated(&self, mesh: &Mesh, f: u32) -> bool { !self.seat.is_empty() && (0..3).any(|k| self.seat.contains(&mesh.place[mesh.indices[3 * f as usize + k] as usize])) }

    /// Where the two go through each other in a pose, in order.
    fn lines(&self, mesh: &Mesh, pose: &Posed) -> Vec<(u32, u32)> {
        let Some(all) = pose.crossed.get() else {
            let mut own = crossings(mesh, &self.a, &pose.tree(&self.a), self.other(), &pose.tree(self.other()));
            if self.b.is_none() { own.retain(|(f, g)| f < g); }
            own.sort_unstable();
            return own;
        };
        let b = self.other();
        let flip = b.faces.len() < self.a.faces.len();
        let (from, to) = if flip { (b, &*self.a) } else { (&*self.a, b) };
        let mut own: Vec<(u32, u32)> = vec![];
        for &f in &from.faces { if let Some(met) = all.get(&f) { for &g in met {
            if !to.has(g) { continue; }
            if self.b.is_none() {
                if f < g { own.push((f, g)); }
            } else {
                // Match the original canonical order even for overlapping patches.
                let (lo, hi) = (f.min(g), f.max(g));
                own.push(if self.a.has(lo) && b.has(hi) { (lo, hi) } else { (hi, lo) });
            }
        } } }
        own.sort_unstable();
        own.dedup();
        own
    }

    /// Measure one pose. Less than `enough` is touching.
    pub fn measure(&self, mesh: &Mesh, pose: &Posed, enough: f64) -> Reading { self.look(mesh, pose, enough, true, None, None) }

    /// The same, but parts that are clear of each other don't say how far.
    pub fn measure_touch(&self, mesh: &Mesh, pose: &Posed, enough: f64) -> Reading { self.look(mesh, pose, enough, false, None, None) }

    /// The same surface sampling as touch, with opt-in local depth witnesses.
    /// Rest/intent filtering is deliberately absent. A joined seat and a
    /// sheet-through estimate remain separate measurements, not local depths.
    pub fn measure_depths(&self, mesh: &Mesh, pose: &Posed, enough: f64, record: &mut dyn FnMut(DepthSample)) -> Reading {
        self.look(mesh, pose, enough, false, None, Some(record))
    }

    /// Precisely which points of this pair were already buried at rest.
    pub fn review_rest(&self, mesh: &Mesh, pose: &Posed, enough: f64) -> ReviewRest {
        let capture = std::cell::RefCell::new(ReviewRest::default());
        self.look(mesh, pose, enough, false, Some(&Review { floor: None, rest: None, capture: Some(&capture), allowed: None }), None);
        capture.into_inner()
    }

    /// Ordinary clip overlap: same contact geometry, but only newly buried
    /// skin, with per-point intention and qualifying rest-area support.
    pub fn measure_review(&self, mesh: &Mesh, pose: &Posed, enough: f64, floor: f64, rest: &ReviewRest, allowed: Option<&dyn Fn([Spot; 2]) -> Option<f64>>) -> Reading {
        self.look(mesh, pose, enough, false, Some(&Review { floor: Some(floor), rest: Some(rest), capture: None, allowed }), None)
    }

    fn look(&self, mesh: &Mesh, pose: &Posed, enough: f64, far: bool, review: Option<&Review<'_>>, mut depths: Option<&mut dyn FnMut(DepthSample)>) -> Reading {
        let floor = review.and_then(|r| r.floor);
        if let Some(sides) = &self.shared {
            let mut r = self.folded(mesh, pose, sides, enough, review, depths);
            if let Some(b) = self.b.as_ref().filter(|_| far && r.depth <= 0.0) { self.apart(mesh, &pose.p, (&pose.tree(&self.a), &pose.tree(b)), enough, &mut r); }
            return r;
        }
        let b = self.other();
        let p = &pose.p[..];
        let mut r = Reading { gap: None, depth: 0.0, crosses: false, spots: None, points: [[0.0; 3]; 2], out: [0.0; 3], inside: 0, affected_share: 0., touch_limit: None, within: None, seat: 0.0, fold: None, set: 0.0, doubt: None };
        if self.a.is_empty() || b.is_empty() { return r; }
        if !far {
            let ((al, ah), (bl, bh)) = (pose.bounds(&self.a), pose.bounds(b));
            if (0..3).any(|k| al[k] > bh[k] || bl[k] > ah[k]) { return r; }
        }
        let (ta, tb) = (pose.tree(&self.a), pose.tree(b));
        let (ta, tb) = (&*ta, &*tb);
        let mut best = Best { depth: 0.0, spots: None, points: [[0.0; 3]; 2], out: [0.0; 3], wraps: 1.0, limit: None };
        let mut crossed = self.lines(mesh, pose);
        crossed.retain(|(f, g)| !self.seated(mesh, *f) && !self.seated(mesh, *g));
        r.crosses = !crossed.is_empty();
        for (side, from, to, tree) in [(0, &*self.a, b, tb), (1, b, &*self.a, ta)] {
            if to.sheet { continue; }
            let wraps = pose.winding(to, tree);
            let (lo, hi) = pose.bounds(to);
            let boxed = |q: V3| (0..3).all(|k| q[k] >= lo[k] && q[k] <= hi[k]);
            // `seated` is how deep it was set there, if it is in the seat: 0 if it was outside.
            let area = floor.map(|_| from.review_area(mesh));
            let mut covered = 0.;
            let mut deep = |q: V3, spot: &dyn Fn() -> Spot, seated: Option<f64>, v: Option<u32>| -> bool {
                if !boxed(q) { return false; }
                if seated.is_none() && review.is_some_and(|r| r.known(side, v, spot())) { return false; }
                let w = wraps.at(tree, q);
                if w <= 0.5 { return false; }
                let Some(h) = tree.closest(q, f64::INFINITY, |_, _| true) else { return false };
                if let Some(was) = seated {
                    r.set = r.set.max(h.t);
                    if h.t - was > r.seat {
                        let there = mesh.on(to.faces[h.face] as usize, p, h.point);
                        r.seat = h.t - was;
                        r.fold = Some(if side == 0 { ([spot(), there], [q, h.point]) } else { ([there, spot()], [h.point, q]) });
                    }
                    return false;
                }
                let limit = if let Some(review) = review {
                    let here = spot();
                    let there = if review.allowed.is_some() { mesh.on(to.faces[h.face] as usize, p, h.point) } else { here };
                    let Some(limit) = review.point(side, v, here, if side == 0 { [here, there] } else { [there, here] }, h.t, enough) else { return false; };
                    limit
                } else { None };
                if let (Some(floor), Some((_, weight)), Some(v)) = (floor, area, v) {
                    if h.t >= floor { covered += weight.get(&v).copied().unwrap_or(0.); }
                }
                if let Some(record) = depths.as_mut().filter(|_| h.t > 0.0) {
                    emit_depth(&mut **record, mesh, from, v, DepthSample { source: spot(), target: mesh.on(to.faces[h.face] as usize, p, h.point),
                        depth: h.t, source_point: q, target_point: h.point, estimated: w < 0.7 });
                }
                if worse(h.t, limit, best.depth, best.limit) {
                    // Out through the nearest skin.
                    let way = if h.t > 1e-9 { scale(sub(h.point, q), 1.0 / h.t) } else { normal(tree.corners(h.face)) };
                    let there = mesh.on(to.faces[h.face] as usize, p, h.point);
                    best = if side == 0 { Best { depth: h.t, spots: Some([spot(), there]), points: [q, h.point], out: way, wraps: w, limit } }
                        else { Best { depth: h.t, spots: Some([there, spot()]), points: [h.point, q], out: scale(way, -1.0), wraps: w, limit } };
                }
                true
            };
            let mut free = 0;
            let mut held = 0;
            for &v in &from.places {
                let seated = self.sunk.get(&v).copied().or_else(|| self.seat.contains(&v).then_some(0.0));
                let at = || { let f = from.face_at(mesh, v) as usize;
                    Spot { face: f, share: [0, 1, 2].map(|k| if mesh.place[mesh.indices[3 * f + k] as usize] == v { 1.0 } else { 0.0 }) } };
                let hit = deep(vertex(p, v as usize), &at, seated, Some(v));
                if seated.is_none() { free += 1; held += hit as usize; }
            }
            r.inside += held;
            if free > 0 && free == held && !self.joined { r.within = Some(side); }
            // Corners miss a broad face that goes through between them.
            let mut faces: Vec<u32> = crossed.iter().map(|c| if side == 0 { c.0 } else { c.1 }).collect();
            faces.sort_unstable();
            faces.dedup();
            for f in faces {
                for i in 0..=4 { for j in 0..=4 - i {
                    let share = [i as f64 / 4.0, j as f64 / 4.0, (4 - i - j) as f64 / 4.0];
                    if share.contains(&1.0) { continue; }
                    let s = Spot { face: f as usize, share };
                    deep(mesh.at(p, s), &|| s, None, None);
                } }
            }
            if let Some((total,_)) = area { r.affected_share = r.affected_share.max(covered / total.max(1e-30)); }
        }
        // A sheet can slide its open edge into a solid rather than be pierced
        // through its middle. In that case the sheet-in-solid depth is the
        // meaningful one, not how far the solid reaches past the sheet.
        let mut slid = false;
        let mut mixed = false;
        if r.crosses && self.a.sheet != b.sheet {
            let (side, sheet, solid, tree) = if b.sheet { (1, b, &*self.a, ta) } else { (0, &*self.a, b, tb) };
            let wraps = pose.winding(solid, tree);
            let (lo,hi) = pose.bounds(solid);
            let depth_at = |q: V3| {
                if (0..3).any(|k|q[k]<lo[k] || q[k]>hi[k]) { return None; }
                let w = wraps.at(tree, q);
                if w <= 0.5 { return None; }
                let h = tree.closest(q, f64::INFINITY, |_, _| true)?;
                (h.t > 1e-9 * mesh.height).then_some((w, h))
            };
            let rest_wraps = std::cell::OnceCell::new();
            let rest_bounds = std::cell::OnceCell::new();
            let mut rim_pairs = vec![];
            for (here, pairs) in rim_intervals(mesh, p, sheet, side, &crossed) {
                let q = mesh.at(p, here);
                let Some((w, h)) = depth_at(q) else { continue };
                rim_pairs.extend(pairs);
                // These interval samples move along the edge as it intersects,
                // so they cannot use a fixed quarter-grid ReviewPoint key.
                // Check this exact skin point at rest before applying intent.
                let there = mesh.on(solid.faces[h.face] as usize, p, h.point);
                let spots = if side == 0 { [here, there] } else { [there, here] };
                let limit = if let Some(review) = review {
                    if review.rest.is_some() {
                        let was = mesh.at(&mesh.rest, here);
                        let (lo,hi) = rest_bounds.get_or_init(|| solid.bounds(&mesh.rest));
                        if (0..3).all(|k|was[k]>=lo[k] && was[k]<=hi[k]) {
                            let wr = rest_wraps.get_or_init(|| Winding::new(&solid.tree));
                            if wr.at(&solid.tree, was) > 0.5 && solid.tree.closest(was, f64::INFINITY, |_, _| true).is_some_and(|h| h.t > 1e-12) { continue; }
                        }
                    }
                    let limit = review.allowed.and_then(|f| f(spots));
                    if limit.is_some_and(|n| h.t <= n + enough) { continue; }
                    limit
                } else { None };
                if let Some(record) = depths.as_mut() {
                    record(DepthSample { source: here, target: there, depth: h.t, source_point: q, target_point: h.point, estimated: w < 0.7 });
                }
                if worse(h.t, limit, best.depth, best.limit) {
                    let way = scale(sub(h.point, q), 1.0 / h.t);
                    best = if side == 0 { Best { depth: h.t, spots: Some(spots), points: [q, h.point], out: way, wraps: w, limit } }
                        else { Best { depth: h.t, spots: Some(spots), points: [h.point, q], out: scale(way, -1.0), wraps: w, limit } };
                }
            }
            if !rim_pairs.is_empty() {
                // Suppress the sheet-through estimate only if *all* crossing
                // regions meet a genuinely buried rim interval. A different
                // central piercing must remain visible, even with an allowed
                // or preexisting rim elsewhere. Its pair-wide fallback depth
                // is explicitly uncertain rather than a claim of local depth.
                slid = crossing_regions(mesh,p,&crossed).is_some_and(|regions| {
                    let rim_regions: HashSet<_> = rim_pairs.iter().map(|&i| regions[i]).collect();
                    regions.iter().all(|r| rim_regions.contains(r))
                });
                mixed = !slid;
            }
        }
        if r.crosses && (self.a.sheet || b.sheet) && !slid {
            // Past a sheet there is no inside. What passes through comes out by
            // the nearer of its ends.
            let (side, from, to, tree) = if b.sheet { (0, &*self.a, b, tb) } else { (1, b, &*self.a, ta) };
            type Past = (f64, Spot, Spot, V3, V3, Option<f64>);
            let mut raw: [Option<Past>; 2] = [None, None];
            let mut fresh: [Option<Past>; 2] = [None, None];
            let mut rest_points: [Vec<u32>; 2] = Default::default();
            for &v in from.places.iter().filter(|v| !self.seat.contains(v)) {
                let q = vertex(p, v as usize);
                let Some(h) = tree.closest(q, f64::INFINITY, |_, _| true) else { continue };
                let f = to.faces[h.face] as usize;
                let there = mesh.on(f, p, h.point);
                // Off the end of the sheet there are no two sides.
                let ends = [0, 1, 2].map(|k| mesh.place[mesh.indices[3 * f + k] as usize]);
                if (0..3).any(|k| there.share[k] < 1e-6 && { let (x, y) = (ends[(k + 1) % 3], ends[(k + 2) % 3]); to.rim.contains(&(x.min(y), x.max(y))) }) { continue; }
                let up = usize::from(dot(sub(q, h.point), normal(tree.corners(h.face))) > 0.0);
                let g = from.face_at(mesh, v) as usize;
                let here = Spot { face: g, share: [0, 1, 2].map(|k| if mesh.place[mesh.indices[3 * g + k] as usize] == v { 1.0 } else { 0.0 }) };
                if raw[up].is_none_or(|x| h.t > x.0) { raw[up] = Some((h.t, here, there, q, h.point, None)); }
                // A sheet has no inside. Preserve the nearer-side estimate;
                // do not let filtering switch sides, or mark both sides at rest.
                let limit = if let Some(review) = review {
                    if review.capture.is_some() {
                        if h.t > 1e-12 { rest_points[up].push(v); }
                        None
                    } else {
                        let Some(limit) = review.point(side, Some(v), here, if side == 0 { [here, there] } else { [there, here] }, h.t, enough) else { continue; };
                        limit
                    }
                } else { None };
                if fresh[up].is_none_or(|x| worse(h.t, limit, x.0, x.5)) {
                    fresh[up] = Some((h.t, here, there, q, h.point, limit));
                }
            }
            if let [Some(x), Some(y)] = raw {
                let which = usize::from(x.0 > y.0);
                if let Some(capture) = review.and_then(|r| r.capture) {
                    capture.borrow_mut().0[side].extend(rest_points[which].iter().copied().map(ReviewPoint::Corner));
                }
                if let Some((d,s,t,q,at,limit)) = fresh[which] {
                    if worse(d, limit, best.depth, best.limit) {
                        let way = norm(sub(at, q));
                        best = if side == 0 { Best { depth: d, spots: Some([s, t]), points: [q, at], out: way, wraps: 1.0, limit } } else { Best { depth: d, spots: Some([t, s]), points: [at, q], out: scale(way, -1.0), wraps: 1.0, limit } };
                    }
                }
            }
            r.doubt = Some(if mixed { "the sheet has a buried rim and a separate or unresolved crossing region; the sheet-through depth is an estimate" } else { SHEET });
        } else if best.depth > 0.0 && best.wraps < 0.7 { r.doubt = Some(HOLE); }
        else if slid && best.depth == 0.0 && review.is_none() {
            r.doubt = Some("the sheet rim enters the solid but no qualifying depth was measured");
        }
        (r.depth, r.spots, r.points, r.out, r.touch_limit) = (best.depth, best.spots, best.points, best.out, best.limit);
        if r.depth <= 0.0 && far { self.apart(mesh, p, (ta, tb), enough, &mut r); }
        r
    }

    /// What of each is in the other. None for parts of one skin, and for sheets,
    /// where there is no telling which way is out.
    pub fn inside(&self, mesh: &Mesh, pose: &Posed) -> Option<Inside> {
        let b = self.b.as_ref()?;
        if self.shared.is_some() || self.a.sheet || b.sheet { return None; }
        let p = &pose.p[..];
        let crossed = self.lines(mesh, pose);
        let one = |side: usize, from: &Patch, to: &Patch| {
            let tree = pose.tree(to);
            let wraps = Winding::new(&tree);
            let (lo, hi) = to.bounds(p);
            let within = |q: V3| (0..3).all(|k| q[k] >= lo[k] && q[k] <= hi[k]) && wraps.at(&tree, q) > 0.5;
            let mut faces: Vec<u32> = crossed.iter().filter(|(f, g)| !self.seated(mesh, *f) && !self.seated(mesh, *g)).map(|c| if side == 0 { c.0 } else { c.1 }).collect();
            faces.extend(from.places.iter().filter(|v| !self.seat.contains(v) && within(vertex(p, **v as usize))).filter_map(|v| mesh.around[*v as usize].iter().copied().find(|f| from.has(*f))));
            faces.sort_unstable();
            faces.dedup();
            let shares = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [1.0 / 3.0; 3]];
            faces.into_iter().filter(|f| !self.seated(mesh, *f)).flat_map(|f| shares.map(|share| Spot { face: f as usize, share })).map(|s| (mesh.at(p, s), s)).filter(|x| within(x.0)).collect()
        };
        Some(Inside([one(0, &self.a, b), one(1, b, &self.a)]))
    }

    /// How far the first has to go along `way` for what is in the second to be out
    /// of it, with the place on each that comes out last. After that come the
    /// next, each some way from those before it, since a joint may move one place
    /// and hardly another. None where most of it finds no way out.
    pub fn escape(&self, mesh: &Mesh, pose: &Posed, inside: &Inside, way: V3, many: usize) -> Option<Vec<(f64, [Spot; 2], [V3; 2])>> {
        let b = self.b.as_ref()?;
        let mut all: Vec<(f64, Spot, bool, V3, V3, usize)> = vec![];
        // A line can slip out between two faces, right through their edge, so it may try again beside there.
        let mut lost = 0;
        let aside = norm(cross(way, if way[0].abs() < 0.6 { [1.0, 0.3, 0.2] } else { [0.2, 1.0, 0.3] }));
        for (side, to, way) in [(0, b, way), (1, &self.a, scale(way, -1.0))] {
            let tree = pose.tree(to);
            for (q, s) in &inside.0[side] {
                let go = |off: f64| tree.raycast_on(add(*q, scale(aside, off * mesh.height)), way, 0.0, f64::INFINITY, |f| dot(normal(tree.corners(f)), way) > 0.0);
                let h = go(0.0).or_else(|| go(1e-4)).or_else(|| go(-1e-4));
                let Some(h) = h else { lost += 1; continue };
                all.push((h.t, *s, side == 0, *q, h.point, to.faces[h.face] as usize));
            }
        }
        if all.is_empty() || 4 * lost > inside.0[0].len() + inside.0[1].len() { return None; }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<(f64, [Spot; 2], [V3; 2])> = vec![];
        for (far, s, first, q, at, face) in all {
            if out.len() == many { break; }
            if out.iter().any(|o| len(sub(o.2[!first as usize], q)) < 0.05 * mesh.height) { continue; }
            let t = mesh.on(face, &pose.p, at);
            out.push(if first { (far, [s, t], [q, at]) } else { (far, [t, s], [at, q]) });
        }
        Some(out)
    }

    /// The smallest distance between two parts that are clear of each other.
    fn apart(&self, mesh: &Mesh, p: &[f32], (ta, tb): (&Bvh, &Bvh), enough: f64, r: &mut Reading) {
        let b = self.other();
        let mut least = f64::INFINITY;
        let mut best: Option<(Spot, Spot, V3, V3)> = None;
        // Joined parts are always near each other beside their seat. Two places are
        // apart from that where the way between them along the skin, which has to go
        // through the join, is twice as long as straight across.
        let from_join = self.joined.then(|| self.from_join.get_or_init(|| { let mut near = Near::default(); mesh.along(self.join.iter().copied(), f64::INFINITY, &mut near); near.best }));
        let came = |s: Spot, t: Spot, d: f64| from_join.is_none_or(|far| {
            let way = |s: Spot| (0..3).map(|k| far[mesh.place[mesh.indices[3 * s.face + k] as usize] as usize]).fold(f64::INFINITY, f64::min);
            way(s) + way(t) > 2.0 * d.max(enough)
        });
        for (side, from, to, tree) in [(0, &*self.a, b, tb), (1, b, &*self.a, ta)] {
            for &v in from.places.iter().filter(|v| !self.seat.contains(v)) {
                let q = vertex(p, v as usize);
                let Some(h) = tree.closest(q, least, |f, _| !self.seated(mesh, to.faces[f])) else { continue };
                if h.t >= least { continue; }
                let f = from.face_at(mesh, v) as usize;
                let s = Spot { face: f, share: [0, 1, 2].map(|k| if mesh.place[mesh.indices[3 * f + k] as usize] == v { 1.0 } else { 0.0 }) };
                let t = mesh.on(to.faces[h.face] as usize, p, h.point);
                if !came(s, t, h.t) { continue; }
                least = h.t;
                best = Some(if side == 0 { (s, t, q, h.point) } else { (t, s, h.point, q) });
            }
        }
        // Two edges can pass nearer than any corner does.
        if least.is_finite() {
            // How far along the skin each face is from the join, and the ball it is in.
            // Both rule out most pairs before any edge is looked at.
            let ways = |of: &Patch| -> Option<Vec<f64>> { from_join.map(|far| of.faces.iter().map(|&f| mesh.own(f).iter().map(|&v| far[v as usize]).fold(f64::INFINITY, f64::min)).collect()) };
            let ball = |c: &[V3; 3]| { let m = scale(add(add(c[0], c[1]), c[2]), 1.0 / 3.0); (m, c.iter().map(|v| len(sub(*v, m))).fold(0.0, f64::max)) };
            let (wa, wb) = (ways(&self.a), ways(b));
            let balls: Vec<(V3, f64)> = (0..b.faces.len()).map(|g| ball(&tb.corners(g))).collect();
            for (i, &f) in self.a.faces.iter().enumerate().filter(|(_, f)| !self.seated(mesh, **f)) {
                let c = ta.corners(i);
                let (mid, round) = ball(&c);
                let (lo, hi) = box_of(&c);
                tb.faces_near(lo, hi, least, |g, near| {
                    // Nearer than this they may count: `came`, the other way about.
                    let most = match (&wa, &wb) { (Some(x), Some(y)) => { let w = x[i] + y[g]; if w <= 2.0 * enough { return; } near.min(0.5 * w) } _ => *near };
                    if len(sub(mid, balls[g].0)) - round - balls[g].1 > most * (1.0 + 1e-9) || self.seated(mesh, b.faces[g]) { return; }
                    let d = tb.corners(g);
                    for x in 0..3 { for y in 0..3 {
                        let (u, v) = between_edges([c[x], c[(x + 1) % 3]], [d[y], d[(y + 1) % 3]]);
                        let l = len(sub(u, v));
                        if l >= *near || l >= most { continue; }
                        *near = l;
                        least = l;
                        best = Some((mesh.on(f as usize, p, u), mesh.on(b.faces[g] as usize, p, v), u, v));
                    } }
                });
            }
        }
        let Some((s, t, u, v)) = best else { return };
        r.gap = Some(least);
        r.spots = Some([s, t]);
        r.points = [u, v];
        r.out = if least > 1e-9 { scale(sub(u, v), 1.0 / least) } else { normal(corners(p, &mesh.indices, t.face)) };
    }

    /// Two parts of one skin, or one part, folded until it goes into itself.
    ///
    /// Skin that is all one piece can't get inside itself without a line where it
    /// goes through. So this starts from those lines, leaves out the ones where a
    /// fold only meets what is next to it, and follows the buried skin from there.
    /// How deep it is, is how far back to the skin it went through.
    fn folded(&self, mesh: &Mesh, pose: &Posed, sides: &[u8], enough: f64, review: Option<&Review<'_>>, mut depths: Option<&mut dyn FnMut(DepthSample)>) -> Reading {
        let floor = review.and_then(|r| r.floor);
        let mut r = Reading { gap: None, depth: 0.0, crosses: false, spots: None, points: [[0.0; 3]; 2], out: [0.0; 3], inside: 0, affected_share: 0., touch_limit: None, within: None, seat: 0.0, fold: None, set: 0.0, doubt: None };
        if self.a.is_empty() || self.other().is_empty() { return r; }
        if self.a.sheet || self.other().sheet { r.doubt = Some("a sheet can't be measured against skin it is part of"); return r; }
        let p = &pose.p[..];
        let lines = self.lines(mesh, pose);
        if lines.is_empty() { return r; }
        let tree = pose.all(mesh);
        let whole = pose.wraps.get_or_init(|| Winding::new(tree));
        let own = |f: usize| mesh.own(f as u32);
        let far = 2.0 * self.reach;
        let mut near = Near::default();
        let buried = |q: V3, up: V3| len(up) > 0.5 && whole.at(tree, add(q, scale(up, 1e-4 * mesh.height))) > 0.6;
        // The two sides of a thin part, each behind the other at rest. Where they go
        // through each other the part is squeezed, not folded.
        let pinched = |f: u32, g: u32| {
            let (c, d) = (corners(&mesh.rest, &mesh.indices, f as usize), corners(&mesh.rest, &mesh.indices, g as usize));
            let off = sub(scale(add(add(d[0], d[1]), d[2]), 1.0 / 3.0), scale(add(add(c[0], c[1]), c[2]), 1.0 / 3.0));
            dot(off, normal(c)) < 0.0 && dot(off, normal(d)) > 0.0
        };
        // Which lines are between skin that is far apart along the skin.
        let mut starts: [Vec<u32>; 2] = Default::default();
        let mut folds = vec![];
        for same in lines.chunk_by(|x, y| x.0 == y.0) {
            let f = same[0].0;
            // What a pose before this one asked too is known.
            let mut close: Vec<Option<bool>> = { let known = self.close.lock().unwrap(); same.iter().map(|l| known.get(l).copied()).collect() };
            for (l, c) in same.iter().zip(&mut close) { if c.is_none() {
                if mesh.far_at_rest(f, l.1, far) { *c = Some(false); } else if self.b.is_none() && pinched(f, l.1) { *c = Some(true); }
            } }
            let ask: Vec<u32> = same.iter().zip(&close).filter(|x| x.1.is_none()).map(|x| x.0 .1).collect();
            if !ask.is_empty() {
                let mut told = mesh.close_to(f, &ask, far, &mut near).into_iter();
                for c in close.iter_mut().filter(|c| c.is_none()) { *c = told.next(); }
                self.close.lock().unwrap().extend(same.iter().zip(&close).map(|(l, c)| (*l, c.unwrap())));
            }
            for (l, c) in same.iter().zip(close) {
                if c.unwrap() { folds.push(*l); continue; }
                starts[0].push(f);
                starts[if self.b.is_some() { 1 } else { 0 }].push(l.1);
            }
        }
        r.crosses = !starts[0].is_empty();
        let trees = self.b.as_ref().map(|b| [&**b, &*self.a].map(|p| { let t = pose.tree(p); (pose.winding(p, &t), t) }));
        // Back out is the nearest skin of the other part. In one part, skin close by
        // that faces the same way only carries on, and the far side of the same limb
        // was as near, and behind, all along.
        let near = std::cell::RefCell::new(near);
        let through = |q: V3, up: V3, was: V3, start: &[u32], side: u8| {
            if let Some(t) = &trees {
                let to: &Patch = if side == 2 { self.other() } else { &self.a };
                let mut h = to.closest_side(&t[2 - side as usize].1, sides, side, q)?;
                h.face = to.faces[h.face] as usize;
                return Some(h);
            }
            // Only looked for once it makes a difference.
            let found = std::cell::OnceCell::new();
            tree.closest(q, f64::INFINITY, |f, up_f| {
                if sides[f] != side { return false; }
                if self.b.is_some() { return true; }
                let back = dot(up_f, up) < 0.0 && dot(sub(q, tree.corners(f)[0]), up_f) < 0.0;
                let (c, d) = (tree.corners(f), corners(&mesh.rest, &mesh.indices, f));
                let middle = |c: [V3; 3]| scale(add(add(c[0], c[1]), c[2]), 1.0 / 3.0);
                let off = sub(was, middle(d));
                let other = dot(off, normal(d)) > 0.25 * len(off) || len(off) > 2.0 * len(sub(q, middle(c)));
                if back == other { return back; }
                found.get_or_init(|| mesh.along(start.iter().copied(), far, &mut near.borrow_mut()));
                if own(f).iter().any(|w| near.borrow().has(*w)) { back } else { other }
            })
        };
        // Skin that is in some third part says nothing of these two. The other part goes
        // around what is in it, though not all the way where it has its hole.
        // One part alone goes around all of its own skin. There, what is in a third part
        // comes out through that one. That skin came to it: at rest it was further off, and not over it.
        let elsewhere = |q: V3, was: V3, by: f64| tree.closest(q, by, |f, up_f| {
            if sides[f] != 0 || dot(sub(q, tree.corners(f)[0]), up_f) >= 0.0 { return false; }
            let (c, d) = (tree.corners(f), corners(&mesh.rest, &mesh.indices, f));
            let middle = |c: [V3; 3]| scale(add(add(c[0], c[1]), c[2]), 1.0 / 3.0);
            let off = sub(was, middle(d));
            len(off) > 2.0 * len(sub(q, middle(c))) && dot(off, normal(d)) > -0.25 * len(off)
        }).is_some();
        // Same answer as `keep`, without asking the whole skin first.
        let outside = |i: usize, q: V3| trees.as_ref().is_some_and(|t| {
            let to = if i == 0 { self.other() } else { &*self.a };
            let Some(h) = to.closest_side(&t[i].1, sides, 2 - i as u8, q) else { return false };
            h.t > enough && (dot(sub(q, h.point), normal(t[i].1.corners(h.face))) > 1e-3 * h.t || t[i].0.at(&t[i].1, q) < 0.4)
        });
        for (i, from) in [&self.a, self.other()].into_iter().enumerate() {
            let area = floor.map(|_| from.review_area(mesh));
            let mut covered = 0.;
            let mut keep = |q: V3, up: V3, was: V3, start: &[u32], spot: Spot, v: Option<u32>| -> Option<bool> {
                let Some(h) = through(q, up, was, start, if self.b.is_some() { 2 - i as u8 } else { 1 }) else { return Some(false) };
                // In front of the other's skin, it is not in the other.
                let front = dot(sub(q, h.point), normal(tree.corners(h.face))) > 1e-3 * h.t;
                let other = match &trees { Some(t) => t[i].0.at(&t[i].1, q) < 0.4, None => elsewhere(q, was, h.t) };
                if h.t > enough && (front || other) { return None; }
                let limit = if let Some(review) = review {
                    let there = if review.allowed.is_some() { mesh.on(h.face, p, h.point) } else { spot };
                    let Some(limit) = review.point(i, v, spot, if i == 0 { [spot, there] } else { [there, spot] }, h.t, enough) else { return Some(false); };
                    limit
                } else { None };
                if let (Some(floor), Some((_, weight)), Some(v)) = (floor, area, v) {
                    if h.t >= floor { covered += weight.get(&v).copied().unwrap_or(0.); }
                }
                if let Some(record) = depths.as_mut().filter(|_| h.t > 0.0) {
                    emit_depth(&mut **record, mesh, from, v, DepthSample { source: spot, target: mesh.on(h.face, p, h.point),
                        depth: h.t, source_point: q, target_point: h.point, estimated: true });
                }
                if worse(h.t, limit, r.depth, r.touch_limit) {
                    r.touch_limit = limit;
                    let there = mesh.on(h.face, p, h.point);
                    let way = scale(sub(h.point, q), 1.0 / h.t.max(1e-12));
                    r.depth = h.t;
                    (r.spots, r.points, r.out) = if i == 0 { (Some([spot, there]), [q, h.point], way) } else { (Some([there, spot]), [h.point, q], scale(way, -1.0)) };
                }
                Some(h.t > enough)
            };
            let mut faces = std::mem::take(&mut starts[i]);
            faces.sort_unstable();
            faces.dedup();
            let mut seen: HashSet<u32> = faces.iter().flat_map(|&f| own(f as usize)).collect();
            // A limb can go in through the fold at its own root. That much is its seat,
            // and what is buried past it is not.
            if self.b.is_some() { seen.extend(folds.iter().flat_map(|l| own(if i == 0 { l.0 } else { l.1 } as usize))); }
            let mut todo: Vec<u32> = seen.iter().copied().collect();
            todo.sort_unstable();
            let mine: HashSet<u32> = from.places.iter().copied().collect();
            while let Some(v) = todo.pop() {
                let q = vertex(p, v as usize);
                let up = vertex(&pose.n, v as usize);
                if !self.seat.contains(&v) && outside(i, q) { continue; }
                if !buried(q, up) { continue; }
                if !self.seat.contains(&v) {
                    let f = from.face_at(mesh, v) as usize;
                    let spot = Spot { face: f, share: own(f).map(|w| if w == v { 1.0 } else { 0.0 }) };
                    let Some(deep) = keep(q, up, vertex(&mesh.rest, v as usize), &[v], spot, Some(v)) else { continue };
                    r.inside += deep as usize;
                }
                for &(w, _) in &mesh.next[v as usize] { if mine.contains(&w) && seen.insert(w) { todo.push(w); } }
            }
            // A broad face can go through with no corner in.
            if r.inside == 0 || review.is_some_and(|r| r.capture.is_some()) {
                for f in faces {
                    for a in 0..=4 { for b in 0..=4 - a {
                        let s = Spot { face: f as usize, share: [a as f64 / 4.0, b as f64 / 4.0, (4 - a - b) as f64 / 4.0] };
                        let q = mesh.at(p, s);
                        let up = norm(mesh.at(&pose.n, s));
                        if s.share.contains(&1.0) || review.is_some_and(|r| r.known(i, None, s)) { continue; }
                        if !outside(i, q) && buried(q, up) { keep(q, up, mesh.at(&mesh.rest, s), &own(f as usize), s, None); }
                    } }
                }
            }
            if let Some((total,_)) = area { r.affected_share = r.affected_share.max(covered / total.max(1e-30)); }
        }
        // In the seat, only how far the two sides of the fold go past each other.
        for (f, g) in folds {
            let (c, d) = (corners(p, &mesh.indices, f as usize), corners(p, &mesh.indices, g as usize));
            for (side, c, d, f, g) in [(0, c, d, f, g), (1, d, c, g, f)] {
                let up = normal(d);
                for (k, v) in own(f as usize).into_iter().enumerate() {
                    let deep = -dot(sub(c[k], d[0]), up);
                    if deep <= r.seat || !buried(c[k], vertex(&pose.n, v as usize)) { continue; }
                    let (at, middle) = (add(c[k], scale(up, deep)), scale(add(add(d[0], d[1]), d[2]), 1.0 / 3.0));
                    let mut share = [0.0; 3];
                    share[k] = 1.0;
                    let (spot, there) = (Spot { face: f as usize, share }, mesh.on(g as usize, p, middle));
                    r.seat = deep;
                    r.fold = Some(if side == 0 { ([spot, there], [c[k], at]) } else { ([there, spot], [at, c[k]]) });
                }
            }
        }
        r.set = r.seat;
        r
    }
}

/// Half the width of a ring of points across its narrow way: the radius of a round
/// one. A limb that lies along the body has a long join, and folds no wider for it.
fn half_width(ring: &[V3]) -> f64 {
    let n = ring.len().max(1) as f64;
    let middle = scale(ring.iter().fold([0.0; 3], |m, p| add(m, *p)), 1.0 / n);
    let mut c = [[0.0; 3]; 3];
    for p in ring { let d = sub(*p, middle); for i in 0..3 { for j in 0..3 { c[i][j] += d[i] * d[j] / n; } } }
    // The middle one of the three spreads (Smith, "Eigenvalues of a symmetric 3x3 matrix", 1961).
    let mean = (c[0][0] + c[1][1] + c[2][2]) / 3.0;
    let off = c[0][1].powi(2) + c[0][2].powi(2) + c[1][2].powi(2);
    let size = (((0..3).map(|i| (c[i][i] - mean).powi(2)).sum::<f64>() + 2.0 * off) / 6.0).sqrt();
    if size <= 1e-15 { return (2.0 * mean).sqrt(); }
    let b: [V3; 3] = [0, 1, 2].map(|i| [0, 1, 2].map(|j| (c[i][j] - if i == j { mean } else { 0.0 }) / size));
    let turn = (0.5 * dot(b[0], cross(b[1], b[2]))).clamp(-1.0, 1.0).acos() / 3.0;
    let (most, least) = (mean + 2.0 * size * turn.cos(), mean + 2.0 * size * (turn + std::f64::consts::TAU / 3.0).cos());
    (2.0 * (3.0 * mean - most - least).max(0.0)).sqrt()
}

fn normal([a, b, c]: [V3; 3]) -> V3 { norm(cross(sub(b, a), sub(c, a))) }

/// Every two triangles of two parts that go through each other. Triangles that
/// share a corner only meet there.
fn crossings(mesh: &Mesh, a: &Patch, ta: &Bvh, b: &Patch, tb: &Bvh) -> Vec<(u32, u32)> {
    let mut out = vec![];
    if b.is_empty() { return out; }
    for (i, &f) in a.faces.iter().enumerate() {
        let c = ta.corners(i);
        let (lo, hi) = box_of(&c);
        let own = [0, 1, 2].map(|k| mesh.place[mesh.indices[3 * f as usize + k] as usize]);
        tb.faces_near(lo, hi, 0.0, |j, _| {
            let g = b.faces[j];
            if (0..3).any(|k| own.contains(&mesh.place[mesh.indices[3 * g as usize + k] as usize])) { return; }
            if cuts(&c, &tb.corners(j)) { out.push((f, g)); }
        });
    }
    out
}

/// How far one part goes between two poses, next to the other as a whole. Each
/// is what `Patch::some` gives.
pub fn travels(own: [&[V3]; 2], other: [&[V3]; 2]) -> f64 {
    let mean = |a: &[V3]| scale(a.iter().fold([0.0; 3], |m, p| add(m, *p)), 1.0 / a.len().max(1) as f64);
    let went = sub(mean(other[1]), mean(other[0]));
    own[0].iter().zip(own[1]).map(|(p, q)| len(sub(sub(*q, *p), went))).fold(0.0, f64::max)
}

/// How far a point goes along `way` for each degree a joint at `joint` turns,
/// and the axis that takes it there.
pub fn lever(joint: V3, point: V3, way: V3) -> (f64, V3) {
    let turn = cross(sub(point, joint), way);
    (len(turn).to_radians(), norm(turn))
}

use gb_core::field_fact::{FieldFact, FieldGroup};

const TOUCH_FIELDS: &[FieldFact] = &[
    FieldFact::with_example("between", "Required two part/region/group names, or bone:NAME for skin carried by a bone. + joins several on one side; an unsuffixed name may resolve separate mirrored sides. Repeating the same paired name measures between its two sides.", r#"["hand_L","body"]"#),
    FieldFact::new("as", "Required clear (stay apart), rest (touch or slide on surface), or press (soft contact up to depth). Review intent, not a movement constraint; last applicable row wins."),
    FieldFact::new("gap", "Nonnegative minimum separation in recipe units, default 0; only as clear."),
    FieldFact::new("depth", "Positive maximum allowed penetration in recipe units; required for as press, forbidden otherwise."),
    FieldFact::with_example("clips", "Optional nonempty array of declared clip names; omitted means every clip.", r#"["walk","turn"]"#),
    FieldFact::new("start", "Nonnegative seconds, default 0; must precede end."),
    FieldFact::new("end", "Seconds strictly after start; omitted means unbounded, evaluated at sampled clip times."),
    FieldFact::new("note", "Optional annotation; accepted and not evaluated."),
];
const TOUCH_KINDS: &[FieldFact] = &[
    FieldFact::new("clear", "Keep parts apart, optionally by gap in recipe units."),
    FieldFact::new("rest", "Expect touching or sliding on surface; report separation or excess penetration."),
    FieldFact::new("press", "Expect contact; permit penetration up to positive depth in recipe units, without generating deformation."),
];

pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("motion.touches", TOUCH_FIELDS),
        FieldGroup::new("motion.touches.as", TOUCH_KINDS)]
}

#[cfg(test)]
mod field_tests {
    use super::*;
    use serde_json::{json, Value};
    #[test]
    fn touch_lookup_matches_accepted_keys_and_kinds() {
        assert_eq!(TOUCH_KINDS.iter().map(|f| f.key).collect::<Vec<_>>(),
            vec![Kind::Clear.name(), Kind::Rest.name(), Kind::Press.name()]);
        let recipe = gb_core::Recipe(json!({"motion":{"touches":[
            {"between":["hand_L","body"],"as":"clear","gap":0.02,"clips":["walk"],"start":0.1,"end":0.5,"note":"test"},
            {"between":["hand_R","body"],"as":"press","depth":0.01},
            {"between":["tail","body"],"as":"rest"}
        ]}}));
        let rows = recipe.0["motion"]["touches"].as_array().unwrap();
        let fields: std::collections::BTreeSet<_> = rows.iter().flat_map(|r| r.as_object().unwrap().keys().map(String::as_str)).collect();
        assert_eq!(fields, TOUCH_FIELDS.iter().map(|f| f.key).collect::<std::collections::BTreeSet<_>>());
        let read = Meant::read(&recipe).unwrap();
        assert_eq!(read[0].gap, 0.02);
        assert!(read[0].on("walk", 0.3) && !read[0].on("turn", 0.3));
        assert_eq!(read[1].depth, 0.01);
        assert!(read[2].on("walk", 10.));
        let mut invalid=recipe.clone();
        invalid.0["motion"]["touches"][0]["unknown"] = json!(true);
        let e=Meant::read(&invalid).unwrap_err(); let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap(); assert_eq!(d.code,"motion.touchField"); assert_eq!(d.path,"/motion/touches/0/unknown"); assert_eq!(d.received,Some(json!("unknown"))); assert!(d.allowed["enum"].as_array().unwrap().iter().any(|x|x=="depth"));
        for group in field_groups() { for field in group.fields {
            assert!(!field.fact.is_empty());
            if let Some(example) = field.example { serde_json::from_str::<Value>(example).unwrap(); }
        } }
    }
}

/// How two parts are meant to meet: a row of a recipe's `motion.touches`.
#[derive(Clone, Debug)]
pub struct Meant {
    pub path: String,
    pub between: [String; 2],
    pub kind: Kind,
    /// The space to keep where they must stay clear, in recipe units.
    pub gap: f64,
    /// How deep the skin of one may go into the other, in recipe units.
    pub depth: f64,
    /// Every clip where there are none.
    pub clips: Vec<String>,
    /// Seconds.
    pub span: (f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// They stay apart.
    Clear,
    /// They touch, and one may go along the other.
    Rest,
    /// Soft skin gives way, by up to `depth`.
    Press,
}

impl Kind { pub fn name(self) -> &'static str { match self { Kind::Clear => "clear", Kind::Rest => "rest", Kind::Press => "press" } } }

impl Meant {
    /// A recipe's `motion.touches`.
    pub fn read(recipe: &gb_core::Recipe) -> anyhow::Result<Vec<Meant>> {
        let Some(all) = recipe.get("motion").get("touches") else { return Ok(vec![]) };
        let bad = |code:&'static str,path: &str, message: &str, received:Option<Value>,allowed:Value| anyhow::Error::from(gb_core::diagnostic::Diagnostic::error(code, gb_core::json::s(&recipe.0, "name").unwrap_or("recipe"), path, message,received,allowed));
        let rows = all.as_array().ok_or_else(|| bad("motion.touchesType","/motion/touches", "touches is a list",Some(all.clone()),json!({"type":"array"})))?;
        rows.iter().enumerate().map(|(i, v)| {
            let path = format!("/motion/touches/{i}");
            let o = v.as_object().ok_or_else(|| bad("motion.touchType",&path, "a touch is an object",Some(v.clone()),json!({"type":"object"})))?;
            if let Some(k) = o.keys().find(|k| !TOUCH_FIELDS.iter().any(|f| f.key == k.as_str())) {
                return Err(bad("motion.touchField",&format!("{path}/{}", gb_core::diagnostic::pointer(k)), "a touch has no such field",Some(json!(k)),json!({"enum":TOUCH_FIELDS.iter().map(|f|f.key).collect::<Vec<_>>() })));
            }
            let two: Vec<String> = v["between"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
            let between: [String; 2] = two.try_into().map_err(|_| bad("motion.touchBetween",&format!("{path}/between"), "a touch is between two parts",v.get("between").cloned(),json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"string"}})))?;
            let kind = match v["as"].as_str() { Some("clear") => Kind::Clear, Some("rest") => Kind::Rest, Some("press") => Kind::Press,
                _ => return Err(bad("motion.touchKind",&format!("{path}/as"), "as is clear, rest or press",v.get("as").cloned(),json!({"enum":["clear","rest","press"]}))) };
            let n = |k: &str, d: f64| match v.get(k) { None => Ok(d), Some(x) => x.as_f64().filter(|x| x.is_finite() && *x >= 0.0).ok_or_else(|| bad("motion.touchNumber",&format!("{path}/{k}"), "expected a number, 0 or more",Some(x.clone()),json!({"type":"number","minimum":0}))) };
            for (k, on) in [("gap", Kind::Clear), ("depth", Kind::Press)] {
                if v.get(k).is_some() && kind != on { return Err(bad("motion.touchFieldKind",&format!("{path}/{k}"), &format!("{k} is only for a touch that is {:?}", on.name()),v.get(k).cloned(),json!({"not":{},"description":format!("Field is absent unless as={}",on.name())}))); }
            }
            if kind == Kind::Press && n("depth", 0.0)? == 0.0 { return Err(bad("motion.touchPressDepth",&format!("{path}/depth"), "press requires positive depth",v.get("depth").cloned(),json!({"type":"number","exclusiveMinimum":0}))); }
            let clips = match v.get("clips") { None => vec![], Some(c) => c.as_array().filter(|c| !c.is_empty() && c.iter().all(|x| x.is_string())).map(|c| c.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .ok_or_else(|| bad("motion.touchClips",&format!("{path}/clips"), "clips is a list of clip names",Some(c.clone()),json!({"type":"array","minItems":1,"items":{"type":"string"}})))? };
            let span = (n("start", 0.0)?, n("end", f64::INFINITY)?);
            if span.0 >= span.1 { return Err(bad("motion.touchEnd",&format!("{path}/end"), "a touch ends after it starts",v.get("end").cloned(),json!({"type":"number","exclusiveMinimum":span.0}))); }
            Ok(Meant { gap: n("gap", 0.0)?, depth: n("depth", 0.0)?, path, between, kind, clips, span })
        }).collect()
    }

    pub fn on(&self, clip: &str, t: f64) -> bool { (self.clips.is_empty() || self.clips.iter().any(|c| c == clip)) && t >= self.span.0 - 1e-6 && t <= self.span.1 + 1e-6 }
}

/// The parts a mesh's triangles belong to: that of two corners or more, else the first's.
pub fn face_parts(indices: &[u32], part: &[u32]) -> Vec<u32> {
    indices.chunks_exact(3).map(|t| { let [a, b, c] = [0, 1, 2].map(|k| part[t[k] as usize]); if b == c { b } else { a } }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Solid = (Vec<f32>, Vec<u32>);

    /// A box from its middle and half sizes, each side cut into `n` by `n`.
    fn block(at: V3, half: V3, n: usize) -> Solid {
        let (mut p, mut t) = (vec![], vec![]);
        for axis in 0..3 { for side in [-1.0, 1.0] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let base = (p.len() / 3) as u32;
            for i in 0..=n { for j in 0..=n {
                let mut q = [0.0; 3];
                (q[axis], q[u], q[v]) = (side, 2.0 * i as f64 / n as f64 - 1.0, 2.0 * j as f64 / n as f64 - 1.0);
                p.extend([0, 1, 2].map(|k| (at[k] + half[k] * q[k]) as f32));
            } }
            let id = |i: usize, j: usize| base + (i * (n + 1) + j) as u32;
            for i in 0..n { for j in 0..n {
                let [a, b, c, d] = [id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)];
                t.extend(if side > 0.0 { [a, b, c, a, c, d] } else { [a, c, b, a, d, c] });
            } }
        } }
        (p, t)
    }

    fn join(list: &[Solid]) -> (Vec<f32>, Vec<u32>, Vec<usize>) {
        let (mut p, mut t, mut own) = (vec![], vec![], vec![]);
        for (k, (q, u)) in list.iter().enumerate() {
            let base = (p.len() / 3) as u32;
            p.extend(q);
            t.extend(u.iter().map(|i| i + base));
            own.extend(vec![k; u.len() / 3]);
        }
        (p, t, own)
    }

    fn pair_of(mesh: &Mesh, a: &dyn Fn(usize) -> bool, b: Option<&dyn Fn(usize) -> bool>, set: bool) -> Pair {
        Pair::new(mesh, Arc::new(Patch::new(mesh, a)), b.map(|b| Arc::new(Patch::new(mesh, b))), None, &|_, _| set)
    }

    /// Two solids that are where they are given at rest, and what they do there and moved up.
    fn from_rest(a: Solid, b: Solid, set: bool, up: f32) -> (Pair, Reading) {
        let (p, t, own) = join(&[a.clone(), b]);
        let mesh = Mesh::new(p.clone(), t);
        let pair = pair_of(&mesh, &|f| own[f] == 0, Some(&|f| own[f] == 1), set);
        let mut now = p.clone();
        for v in now[..a.0.len()].chunks_exact_mut(3) { v[1] += up; }
        let r = pair.measure(&mesh, &Posed::new(now, p), 1e-3);
        (pair, r)
    }

    /// An overlap at rest is only a seat where the two were built onto each other.
    #[test]
    fn two_that_overlap_at_rest_are_only_seated_if_one_was_set_into_the_other() {
        let host = || block([0.0; 3], [1.0, 0.5, 1.0], 6);
        let through = || block([0.1, 0.7, 0.0], [0.2, 0.3, 0.2], 3);
        let within = || block([0.1, 0.0, 0.0], [0.1, 0.1, 0.1], 3);
        let (pair, r) = from_rest(through(), host(), false, 0.0);
        assert!(!pair.joined && near(r.depth, 0.1) && r.crosses, "{r:?}");
        let (pair, r) = from_rest(within(), host(), false, 0.0);
        assert!(!pair.joined && r.within == Some(0) && near(r.depth, 0.5 - 0.1 / 3.0), "{r:?}");
        // A real mount says how deep it is, and how much deeper it has gone.
        let (pair, r) = from_rest(through(), host(), true, 0.0);
        assert!(pair.joined && r.depth == 0.0 && near(r.set, 0.1) && near(r.seat, 0.0), "{r:?}");
        let (_, r) = from_rest(through(), host(), true, -0.05);
        assert!(near(r.set, 0.15) && near(r.seat, 0.05), "{r:?}");
        let (pair, r) = from_rest(within(), host(), true, 0.0);
        assert!(pair.joined && r.depth == 0.0 && near(r.set, 0.5 - 0.1 / 3.0), "{r:?}");
    }

    /// A post set into a slab, and then bent over beside its seat.
    #[test]
    fn skin_that_a_bend_buries_beside_a_mount_is_counted_and_located() {
        let (post, slab) = (block([0.0, 0.7, 0.0], [0.2, 0.3, 0.2], 6), block([0.0; 3], [2.0, 0.5, 2.0], 8));
        let (p, t, own) = join(&[post.clone(), slab]);
        let mesh = Mesh::new(p.clone(), t);
        let pair = pair_of(&mesh, &|f| own[f] == 0, Some(&|f| own[f] == 1), true);
        let mut last = 0.0;
        for degrees in [0.0f64, 3.0, 50.0] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let mut now = p.clone();
            for v in now[..post.0.len()].chunks_exact_mut(3) { let (x, y) = (v[0] as f64, v[1] as f64 - 0.5); (v[0], v[1]) = ((x * cos + y * sin) as f32, (0.5 - x * sin + y * cos) as f32); }
            // The slab's top is flat, so how deep each corner is, is how far it is under it.
            let under = |p: &[f32], v: usize| (0.5 - p[3 * v + 1] as f64).max(0.0);
            let corners = 0..post.0.len() / 3;
            let (all, more) = corners.fold((0.0f64, 0.0f64), |(a, m), v| (a.max(under(&now, v)), m.max(under(&now, v) - under(&p, v))));
            let r = pair.measure(&mesh, &Posed::new(now.clone(), p.clone()), 1e-3);
            assert!(near(r.set.max(r.depth), all) && near(r.seat.max(r.depth), more), "{degrees}: {all} {more} {r:?}");
            assert!(r.seat >= last - 1e-9, "{r:?}");
            last = r.seat;
            if degrees > 0.0 {
                let (spots, at) = r.fold.unwrap();
                let was = (0.5 - mesh.at(&p, spots[0])[1]).max(0.0);
                assert!(near(0.5 - at[0][1] - was, r.seat) && near(at[1][1], 0.5) && len(sub(mesh.at(&now, spots[0]), at[0])) < 1e-6 && len(sub(mesh.at(&now, spots[1]), at[1])) < 1e-6, "{r:?}");
            }
        }
        assert!(last > 0.1);
    }

    /// Two solids far apart at rest, then as given.
    fn meet(a: Solid, b: Solid) -> Reading {
        let (p, t, own) = join(&[a.clone(), b]);
        let mut rest = p.clone();
        for v in rest[..a.0.len()].chunks_exact_mut(3) { v[1] += 50.0; }
        let mesh = Mesh::new(rest, t);
        let pair = pair_of(&mesh, &|f| own[f] == 0, Some(&|f| own[f] == 1), false);
        assert!(!pair.joined);
        pair.measure(&mesh, &Posed::new(p.clone(), p), 1e-3)
    }
    fn near(a: f64, b: f64) -> bool { (a - b).abs() < 1e-5 }

    #[test]
    fn local_nearest_preserves_the_shared_face_side_mask() {
        let points = vec![0., 0., 0., 1., 0., 0., 0., 1., 0.,
                          0., 0., 1., 1., 0., 1., 0., 1., 1.];
        let mesh = Mesh::new(points.clone(), vec![0, 1, 2, 3, 4, 5]);
        let a = Patch::new(&mesh, &|_| true);
        let b = Patch::new(&mesh, &|f| f == 0);
        let sides = [2, 1]; // face zero is in both patches; B takes precedence
        let q = [0.2, 0.2, 0.1];
        let all = Bvh::new(&points, &mesh.indices);
        let unfiltered = a.tree.closest(q, f64::INFINITY, |_, _| true).unwrap();
        assert_eq!(a.faces[unfiltered.face], 0);
        for (patch, side) in [(&a, 1), (&b, 2)] {
            let old = all.closest(q, f64::INFINITY, |f, _| sides[f] == side).unwrap();
            let new = patch.closest_side(&patch.tree, &sides, side, q).unwrap();
            assert_eq!(patch.faces[new.face] as usize, old.face);
            assert_eq!(new.t, old.t);
            assert_eq!(new.point, old.point);
        }
    }

    #[test]
    fn clear_touching_crossing_and_contained_are_told_apart() {
        let floor = || block([0.0; 3], [1.0, 0.5, 1.0], 6);
        let r = meet(block([0.1, 0.9, 0.0], [0.2, 0.3, 0.2], 3), floor());
        assert!(near(r.gap.unwrap(), 0.1) && r.depth == 0.0 && !r.crosses && near(r.out[1], 1.0), "{r:?}");
        let r = meet(block([0.1, 0.8, 0.0], [0.2, 0.3, 0.2], 3), floor());
        assert!(r.gap.unwrap_or(0.0) < 1e-6 && r.depth < 1e-6, "{r:?}");
        let r = meet(block([0.1, 0.7, 0.0], [0.2, 0.3, 0.2], 3), floor());
        assert!(near(r.depth, 0.1) && r.crosses && near(r.out[1], 1.0) && r.within.is_none() && r.gap.is_none(), "{r:?}");
        // The places are where the pose has them.
        assert!(near(r.points[0][1], 0.4) && near(r.points[1][1], 0.5), "{r:?}");
        let r = meet(block([0.1, 0.0, 0.0], [0.1, 0.1, 0.1], 3), floor());
        assert!(r.within == Some(0) && !r.crosses && near(r.depth, 0.5 - 0.1 / 3.0), "{r:?}");
        // Whichever is named first.
        let r = meet(floor(), block([0.1, 0.0, 0.0], [0.1, 0.1, 0.1], 3));
        assert!(r.within == Some(1) && near(r.depth, 0.5 - 0.1 / 3.0), "{r:?}");
    }

    #[test]
    fn edges_that_pass_and_broad_faces_that_cross_are_not_missed() {
        // Two crossed bars, 0.05 apart along their long edges.
        let bar = |at: V3, along: usize| { let mut h = [0.1; 3]; h[along] = 1.0; block(at, h, 1) };
        let r = meet(bar([0.03, 0.25, 0.0], 0), bar([0.0; 3], 2));
        assert!(near(r.gap.unwrap(), 0.05), "{r:?}");
        // No corner of either is in the other.
        let r = meet(bar([0.03, 0.12, 0.0], 0), bar([0.0; 3], 2));
        assert!(r.crosses && r.depth > 0.05 && r.depth <= 0.08 + 1e-6, "{r:?}");
    }

    #[test]
    fn a_sheet_says_how_far_something_reaches_past_it_and_that_it_is_unsure() {
        let web = { let n = 8; let mut p = vec![]; let mut t = vec![];
            for i in 0..=n { for j in 0..=n { p.extend([i as f32 / 4.0 - 1.0, 0.0, j as f32 / 4.0 - 1.0]); } }
            let id = |i: u32, j: u32| i * (n as u32 + 1) + j;
            for i in 0..n as u32 { for j in 0..n as u32 { t.extend([id(i, j), id(i, j + 1), id(i + 1, j), id(i + 1, j), id(i, j + 1), id(i + 1, j + 1)]); } }
            (p, t) };
        let r = meet(block([0.05, 0.2, 0.05], [0.1, 0.3, 0.1], 4), web.clone());
        assert!(near(r.depth, 0.1) && r.doubt == Some(SHEET), "{r:?}");
        // Behind it is not inside it.
        let r = meet(block([0.05, -0.6, 0.05], [0.1, 0.3, 0.1], 4), web);
        assert!(r.depth == 0.0 && !r.crosses && near(r.gap.unwrap(), 0.3), "{r:?}");
    }

    #[test]
    fn local_depth_samples_reconstruct_actual_source_and_target_points() {
        let (p, t, own) = join(&[block([0.1, 0.7, 0.0], [0.2, 0.3, 0.2], 3),
            block([0.0; 3], [1.0, 0.5, 1.0], 6)]);
        let mesh = Mesh::new(p.clone(), t);
        let pair = pair_of(&mesh, &|f| own[f] == 0, Some(&|f| own[f] == 1), false);
        let pose = Posed::new(p.clone(), p.clone());
        let plain = pair.measure_touch(&mesh, &pose, 1e-3);
        let mut shown = Vec::new();
        let reading = pair.measure_depths(&mesh, &pose, 1e-3, &mut |s| shown.push(s));
        assert_eq!(plain.depth, reading.depth);
        assert_eq!(plain.spots, reading.spots);
        let peak = shown.iter().max_by(|a,b| a.depth.total_cmp(&b.depth)).unwrap();
        assert!(near(peak.depth, 0.1) && !peak.estimated);
        for s in shown {
            let [a,b] = [s.source, s.target].map(|spot| mesh.at(&p,spot));
            assert_ne!(own[s.source.face], own[s.target.face]);
            assert!(near(len(sub(a,b)), s.depth), "{s:?}");
        }
    }

    #[test]
    fn a_long_open_rim_sliding_into_a_solid_measures_the_sheet_not_its_thickness() {
        // At y=0.1 the solid reaches 0.4/0.6 past the sheet, but its rim
        // slides only 0.05 into the side. No sheet corner or quarter-grid
        // point is inside: the rim spans x=-2 to 2 and the solid is off-grid.
        let sheet = (vec![-2., 0.1, 0.15, 2., 0.1, 0.15, 2., 0.1, 2., -2., 0.1, 2.],
                     vec![0, 1, 2, 0, 2, 3]);
        for n in [1, 2, 4] {
            let solid = block([0.43, 0., 0.], [0.08, 0.5, 0.2], n);
            for swap in [false, true] {
                let (a, b) = if swap { (solid.clone(), sheet.clone()) } else { (sheet.clone(), solid.clone()) };
                let r = meet(a, b);
                assert!(r.crosses && near(r.depth, 0.05) && r.doubt != Some(SHEET), "{n}/{swap}: {r:?}");
                let (q, h) = if swap { (r.points[1], r.points[0]) } else { (r.points[0], r.points[1]) };
                assert!(near(q[2], 0.15) && near(h[2], 0.2) && near(len(sub(q, h)), r.depth), "{r:?}");
            }
        }
        let solid = block([0.43, 0., 0.], [0.08, 0.5, 0.2], 2);
        let mut clear = sheet.clone();
        for p in clear.0.chunks_exact_mut(3) { p[2] += 0.06; }
        let r = meet(clear.clone(), solid.clone());
        assert!(!r.crosses && r.depth == 0.0, "{r:?}");

        let (p, t, own) = join(&[sheet, solid]);
        let mut rest = p.clone();
        for v in rest[..clear.0.len()].chunks_exact_mut(3) { v[2] += 0.06; }
        let mesh = Mesh::new(rest.clone(), t.clone());
        let pair = pair_of(&mesh, &|f| own[f] == 0, Some(&|f| own[f] == 1), false);
        let pose = Posed::new(p.clone(), p.clone());
        let uncached = pair.measure(&mesh, &pose, 1e-3);
        let mut samples = vec![];
        let local = pair.measure_depths(&mesh, &pose, 1e-3, &mut |s| samples.push(s));
        assert!(near(local.depth, 0.05), "{local:?}");
        let peak = samples.iter().max_by(|a,b| a.depth.total_cmp(&b.depth)).unwrap();
        assert!(near(peak.depth, 0.05) && own[peak.source.face] == 0 && own[peak.target.face] == 1);
        assert!(near(mesh.at(&p,peak.source)[2], 0.15) && near(mesh.at(&p,peak.target)[2], 0.2));
        pose.cross_all(&mesh);
        let cached = pair.measure(&mesh, &pose, 1e-3);
        assert_eq!(cached.depth, uncached.depth);
        assert_eq!(cached.spots, uncached.spots);
        let at_rest = pair.review_rest(&mesh, &Posed::new(rest.clone(), rest), 1e-3);
        let r = pair.measure_review(&mesh, &pose, 1e-3, 0.01, &at_rest, None);
        assert!(near(r.depth, 0.05), "{r:?}");
        let r = pair.measure_review(&mesh, &pose, 1e-3, 0.01, &at_rest, Some(&|_| Some(0.06)));
        assert!(r.crosses && r.depth == 0.0 && r.touch_limit.is_none(), "{r:?}");
        let r = pair.measure_review(&mesh, &pose, 1e-3, 0.01, &at_rest, Some(&|_| Some(0.02)));
        assert!(near(r.depth, 0.05) && r.touch_limit == Some(0.02), "{r:?}");

        // The same exact dynamic edge point was already inside at rest.
        let mesh = Mesh::new(p.clone(), t);
        let pair = pair_of(&mesh, &|f| own[f] == 0, Some(&|f| own[f] == 1), false);
        let rest = pair.review_rest(&mesh, &pose, 1e-3);
        let r = pair.measure_review(&mesh, &pose, 1e-3, 0.01, &rest, None);
        assert!(r.depth == 0.0 && r.crosses, "{r:?}");
    }

    #[test]
    fn an_existing_rim_must_not_hide_a_separate_middle_piercing() {
        let rim = (vec![-2., 0.1, 0.15, 2., 0.1, 0.15, 2., 0.1, 2., -2., 0.1, 2.],
                   vec![0,1,2,0,2,3]);
        let web = (vec![3.,0.,-1.,5.,0.,-1.,5.,0.,1.,3.,0.,1.], vec![0,1,2,0,2,3]);
        let a=block([0.43,0.,0.],[0.08,0.5,0.2],2);
        let b=block([4.03,0.2,0.],[0.1,0.3,0.1],4);
        let (p,t,own)=join(&[rim.clone(),web.clone(),a,b]);
        let mut rest=p.clone();
        // Shared logical sheet and solid patches, but the middle crossing
        // wasn't present at rest; the rim was. Coarse sheet grid misses b.
        for q in rest[rim.0.len()..rim.0.len()+web.0.len()].chunks_exact_mut(3) { q[1]+=2.; }
        let mesh=Mesh::new(rest.clone(),t);
        let pair=pair_of(&mesh,&|f| own[f]<2,Some(&|f| own[f]>=2),false);
        let at=Posed::new(rest.clone(),rest);
        let known=pair.review_rest(&mesh,&at,1e-3);
        let pose=Posed::new(p.clone(),p);
        let r=pair.measure_review(&mesh,&pose,1e-3,0.01,&known,None);
        assert!(r.crosses && r.depth>=0.08 && r.doubt.is_some_and(|s|s.contains("separate or unresolved crossing")), "{r:?}");
    }

    /// The deepest and nearest are what looking at every corner and face gives,
    /// however the two are turned and sized.
    #[test]
    fn a_way_out_is_as_long_as_it_takes_that_way() {
        // One block goes 0.2 into the side of another, and 1.5 above its underside.
        let (p, i, own) = join(&[block([0.0; 3], [1.0; 3], 4), block([1.8, 0.5, 0.1], [1.0, 1.0, 0.5], 4)]);
        let mut rest = p.clone();
        for v in rest.chunks_exact_mut(3).zip(0..).filter(|(_, k)| *k < p.len() / 6).map(|x| x.0) { v[1] += 50.0; }
        let mesh = Mesh::new(rest, i);
        let pair = pair_of(&mesh, &|f| own[f] == 0, Some(&|f| own[f] == 1), false);
        let pose = Posed::new(p.clone(), p);
        let inside = pair.inside(&mesh, &pose).unwrap();
        for (way, far) in [([-1.0, 0.0, 0.0], 0.2), ([0.0, -1.0, 0.0], 1.5)] {
            let (t, _, [a, b]) = pair.escape(&mesh, &pose, &inside, way, 3).unwrap()[0];
            assert!((t - far).abs() < 1e-3, "{way:?}: {t} for {far}");
            assert!(near(dot(sub(b, a), way), t));
        }
    }

    #[test]
    fn the_same_as_looking_at_every_face() {
        for i in 0..24 {
            let q = quat_normalize([(i as f64 * 0.37).sin(), (i as f64 * 0.71).cos(), (i as f64 * 1.3).sin(), 0.4]);
            let big = 10f64.powi(i % 3 - 1);
            let put = |s: Solid, at: V3| (s.0.chunks_exact(3).flat_map(|v| scale(add(quat_rotate(q, [v[0] as f64, v[1] as f64, v[2] as f64]), at), big).map(|x| x as f32)).collect::<Vec<f32>>(), s.1);
            let a = put(block([0.0; 3], [0.25, 0.12, 0.3], 5), [0.0, 0.05 * (i % 12) as f64, 0.1]);
            let b = put(block([0.0; 3], [0.6, 0.2, 0.5], 5), [0.0; 3]);
            let (p, t, own) = join(&[a.clone(), b.clone()]);
            let face = |f: usize| corners(&p, &t, f);
            let on = |k: usize| (0..own.len()).filter(|f| own[*f] == k).collect::<Vec<_>>();
            let (fa, fb) = (on(0), on(1));
            let tree = Bvh::new(&p, &t);
            let dist = |q: V3, set: &[usize]| tree.closest(q, f64::INFINITY, |f, _| set.binary_search(&f).is_ok()).unwrap().t;
            let wrap = |q: V3, set: &[usize]| set.iter().map(|&f| { let [a, b, c] = face(f).map(|x| sub(x, q)); let (x, y, z) = (len(a), len(b), len(c));
                2.0 * dot(a, cross(b, c)).atan2(x * y * z + dot(a, b) * z + dot(b, c) * x + dot(c, a) * y) }).sum::<f64>() / (4.0 * std::f64::consts::PI);
            let mut deep = 0f64;
            for (from, to) in [(&fa, &fb), (&fb, &fa)] { for &f in from.iter() { for q in face(f) { if wrap(q, to) > 0.5 { deep = deep.max(dist(q, to)); } } } }
            let r = meet(a, b);
            // Points across a crossing face can only add to what corners say.
            assert!(r.depth >= deep - 1e-6 * big && r.depth <= deep + 0.03 * big, "{i}: {} {deep}", r.depth);
            if deep == 0.0 && !r.crosses {
                let least = fa.iter().flat_map(|&f| fb.iter().map(move |&g| (f, g))).map(|(f, g)| { let (c, d) = (face(f), face(g));
                    let mut l = f64::INFINITY;
                    for x in 0..3 { for y in 0..3 { let (u, v) = between_edges([c[x], c[(x + 1) % 3]], [d[y], d[(y + 1) % 3]]); l = l.min(len(sub(u, v))); } }
                    l }).fold(f64::INFINITY, f64::min);
                let least = fa.iter().flat_map(|&f| face(f)).map(|q| dist(q, &fb)).chain(fb.iter().flat_map(|&f| face(f)).map(|q| dist(q, &fa))).fold(least, f64::min);
                assert!((r.gap.unwrap() - least).abs() < 1e-6 * big, "{i}: {:?} {least}", r.gap);
            }
        }
    }

    /// A long bar bent until its end goes through its own middle. The fold near
    /// the bend is its seat, and its own far side is not a fold at all.
    #[test]
    fn a_part_that_folds_into_itself_is_found_past_its_bend() {
        let (p, t) = block([0.0; 3], [0.1, 0.1, 2.0], 40);
        let mesh = Mesh::new(p.clone(), t);
        let pair = pair_of(&mesh, &|_| true, None, true);
        // Normals of the box: the side each vertex was made for.
        let n = |bent: &[f32]| { let mut n = vec![[0.0; 3]; bent.len() / 3]; for f in 0..mesh.indices.len() / 3 { let c = corners(bent, &mesh.indices, f); let m = normal(c); for k in 0..3 { let v = mesh.indices[3 * f + k] as usize; n[v] = add(n[v], m); } }
            n.into_iter().flat_map(|v| norm(v).map(|x| x as f32)).collect::<Vec<f32>>() };
        let r = pair.measure(&mesh, &Posed::new(p.clone(), n(&p)), 1e-3);
        assert!(r.depth == 0.0 && r.seat == 0.0, "{r:?}");
        // Wound into a ring that overlaps its start by a little.
        let wind = |turns: f64| -> Vec<f32> { p.chunks_exact(3).flat_map(|v| { let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64); let r = 4.0 / (std::f64::consts::TAU * turns); let a = z / r; [x, (r + y) * a.cos(), (r + y) * a.sin()].map(|x| x as f32) }).collect() };
        let bent = wind(0.9);
        assert_eq!(pair.measure(&mesh, &Posed::new(bent.clone(), n(&bent)), 1e-3).depth, 0.0);
        let bent = wind(1.06);
        let r = pair.measure(&mesh, &Posed::new(bent.clone(), n(&bent)), 1e-3);
        assert!(r.depth > 0.05 && r.inside > 4, "{r:?}");
    }

    #[test]
    fn a_seat_is_as_wide_as_the_narrow_way_across_its_join() {
        let ring = |a: f64, b: f64| -> Vec<V3> { (0..64).map(|i| { let t = std::f64::consts::TAU * i as f64 / 64.0; let (x, y) = (a * t.cos(), b * t.sin()); [0.6 * x + 3.0, 0.8 * x, y] }).collect() };
        assert!(near(half_width(&ring(0.2, 0.2)), 0.2) && near(half_width(&ring(0.5, 0.1)), 0.1));
        assert_eq!(half_width(&[[1.0; 3]]), 0.0);
    }

    #[test]
    fn skin_in_a_third_part_is_not_counted_against_the_others() {
        let (p, t) = block([0.0; 3], [0.1, 0.1, 2.0], 40);
        let mesh = Mesh::new(p.clone(), t);
        // Both ends of a bar turn back over its middle, a little too low, until they meet.
        let part = |f: usize| { let z = corners(&mesh.rest, &mesh.indices, f).iter().map(|c| c[2] / 3.0).sum::<f64>(); if z < -0.83 { 0 } else if z > 0.83 { 2 } else { 1 } };
        let turn = 0.09;
        let bent: Vec<f32> = p.chunks_exact(3).flat_map(|v| {
            let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64);
            let past = z.abs() - 0.83;
            let a = (past / turn).clamp(0.0, std::f64::consts::PI);
            let on = (past - std::f64::consts::PI * turn).max(0.0);
            let along = z.abs().min(0.83) + (turn - y) * a.sin() - on;
            [x, turn - (turn - y) * a.cos(), along * z.signum()].map(|x| x as f32)
        }).collect();
        let mut n = vec![[0.0; 3]; p.len() / 3];
        for f in 0..mesh.indices.len() / 3 { let m = normal(corners(&bent, &mesh.indices, f)); for k in 0..3 { let v = mesh.indices[3 * f + k] as usize; n[v] = add(n[v], m); } }
        let pose = Posed::new(bent, n.into_iter().flat_map(|v| norm(v).map(|x| x as f32)).collect());
        for (end, side) in [(0, -1.0), (2, 1.0)] {
            let r = pair_of(&mesh, &|f| part(f) == 1, Some(&|f| part(f) == end), true).measure(&mesh, &pose, 1e-3);
            assert!((0.015..0.06).contains(&r.depth), "{r:?}");
            assert!(r.points[0][2] * side > -0.15, "{r:?}");
        }
    }
}
