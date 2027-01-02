//! What each bone's part of the body weighs, where its middle is and how hard it is to turn.
//!
//! The closed skins are filled with thin columns. A place inside several counts once, so a plate
//! sunk into the clay or two shells that overlap don't add up. Each piece of a column goes with
//! the bones of the skin nearest to it, as that skin does when it bends.
//!
//! ```json
//! "physics": {"density": 1000, "parts": [{"on": "tail", "density": 700}, {"on": "head", "mass": 4}]}
//! ```
use crate::{sculpt::err, Asset};
use anyhow::Result;
use gb_core::{bvh::Bvh, field_fact::{FieldFact, FieldGroup}, json as j, math::*, Recipe};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::HashMap;

/// About that of water, and of a body.
const DENSITY: f64 = 1000.0;

pub const PHYSICS_FIELDS: [FieldFact; 2] = [
    FieldFact::with_example("density", "Default mass density in kg/m³, >0 and <=1e9; omitted or null uses 1000. Closed skin volume uses the recipe's metre scale; overlapping volumes count once.", "1000"),
    FieldFact::with_example("parts", "Array of disjoint bone/limb mass overrides. Each selects bones with measured closed skin and exactly one of density or mass. Omitted or null means no overrides.", r#"[{"on":"head","mass":4}]"#),
];
pub const PHYSICS_PART_FIELDS: [FieldFact; 3] = [
    FieldFact::with_example("on", "Required resolved bone or limb name; omit _L/_R for both sides. A selected bone cannot occur in another override. At least one selected bone must have measured closed skin.", r#""tail""#),
    FieldFact::with_example("density", "Override density in kg/m³, >0 and <=1e9; mutually exclusive with mass. Applied to selected bones' measured closed volume.", "700"),
    FieldFact::with_example("mass", "Total override mass in kg, >0 and <=1e9; mutually exclusive with density. Divided by selected measured volume to obtain common density, distributing mass proportionally by closed volume. No measured volume is an error.", "4"),
];

pub fn field_groups() -> Vec<FieldGroup> {
    vec![FieldGroup::new("physics", &PHYSICS_FIELDS), FieldGroup::new("physics.parts", &PHYSICS_PART_FIELDS).rows()]
}
/// Columns across the longest side of the creature. A thin limb then still has several.
pub const COLUMNS: usize = 240;
/// The most work: columns looked at for a triangle, crossings kept in memory, and pieces of columns.
const MOST: [usize; 3] = [400_000_000, 8_000_000, 40_000_000];

/// In kilograms, metres and kilogram square metres. `at` is the centre of mass in the scene, and `turn` how hard it
/// is to turn about it: xx, yy, zz, xy, yz, zx.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mass { pub mass: f64, pub at: V3, pub turn: [f64; 6] }

pub struct Masses {
    /// One for each bone, in order. A bone with no skin of its own weighs nothing.
    pub bones: Vec<Mass>,
    /// Skins that aren't closed, so that what is inside them isn't known: their region and area in square metres.
    pub open: Vec<(String, f64)>,
    /// The volume of each bone's part in cubic metres, and how far two halves of the columns are apart on it, as a share.
    pub volume: Vec<(f64, f64)>,
    /// How wide a column is, in metres.
    pub cell: f64,
    /// Where the mesh doesn't settle what is inside it, so that the weight of these bones is a guess.
    pub doubts: Vec<Doubt>,
    /// Bones with skin that isn't closed, and which the recipe gives no mass.
    pub unshut: std::collections::BTreeSet<usize>,
}

/// A skin that can be read more than one way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doubt {
    /// The bones it goes with.
    pub bones: Vec<usize>,
    /// Edges where several skins meet and nothing says which of them belong together, though it changes what is inside.
    pub edges: usize,
    /// Columns that go into it and never come out. What is past there isn't counted.
    pub columns: usize,
    /// One such place, in recipe units.
    pub at: V3,
}

impl Masses {
    /// Whether what this bone carries is known. A bone with no skin at all weighs nothing, and that is known.
    pub fn known(&self, a: &Asset, bone: usize) -> Result<(), String> {
        let name = &a.bones[bone].name;
        if self.doubts.iter().any(|d| d.bones.contains(&bone)) { return Err(format!("the weight of {name} is a guess, because its skin can be read more than one way")); }
        if self.unshut.contains(&bone) { return Err(format!("the weight of {name} isn't known, because some of its skin isn't closed")); }
        Ok(())
    }
    /// A bone's own part as a solver takes it: in SI units, from its joint and along the scene's axes, which a bone at rest
    /// has too. An error says why it can't be simulated.
    pub fn body(&self, a: &Asset, bone: usize, s: f64) -> Result<Mass, String> {
        let (m, name) = (self.bones[bone], &a.bones[bone].name);
        if self.doubts.iter().any(|d| d.bones.contains(&bone)) { return Err(format!("the weight of {name} is a guess, because its skin can be read more than one way")); }
        if !m.mass.is_finite() { return Err(format!("{name} has no valid weight")); }
        if m.mass <= 0.0 { return Err(format!("{name} has no weight of its own")); }
        // A real solid resists turning about each axis no more than about the other two together.
        let [xx, yy, zz, xy, yz, zx] = m.turn;
        let minors = [xx, xx * yy - xy * xy, xx * (yy * zz - yz * yz) - xy * (xy * zz - yz * zx) + zx * (xy * yz - yy * zx)];
        if !m.turn.iter().chain(&m.at).all(|x| x.is_finite()) || minors.iter().any(|x| *x <= 0.0) || xx > yy + zz || yy > zz + xx || zz > xx + yy {
            return Err(format!("{name} has no valid inertia"));
        }
        Ok(Mass { at: sub(m.at, scale(a.bones[bone].rest, s)), ..m })
    }
}

/// Sums from which a mass comes: how much, times where, times where twice.
#[derive(Clone, Copy, Default)]
struct Sums { m: f64, p: V3, q: [f64; 6] }
impl Sums {
    fn add(&mut self, o: &Sums, k: f64) {
        self.m += k * o.m;
        for i in 0..3 { self.p[i] += k * o.p[i]; }
        for i in 0..6 { self.q[i] += k * o.q[i]; }
    }
    /// A block with its middle at `p`.
    fn block(p: V3, size: V3) -> Sums {
        let m = size[0] * size[1] * size[2];
        let own = |k: usize| m * size[k] * size[k] / 12.0;
        Sums { m, p: scale(p, m), q: [m * p[0] * p[0] + own(0), m * p[1] * p[1] + own(1), m * p[2] * p[2] + own(2), m * p[0] * p[1], m * p[1] * p[2], m * p[2] * p[0]] }
    }
    fn mass(&self) -> Mass {
        if self.m <= 0.0 { return Mass::default(); }
        let c = scale(self.p, 1.0 / self.m);
        let q = |k: usize, a: usize, b: usize| self.q[k] - self.m * c[a] * c[b];
        let (x, y, z) = (q(0, 0, 0), q(1, 1, 1), q(2, 2, 2));
        Mass { mass: self.m, at: c, turn: [y + z, z + x, x + y, -q(3, 0, 1), -q(4, 1, 2), -q(5, 2, 0)] }
    }
}

/// Several as one.
pub fn together<'a>(all: impl IntoIterator<Item = &'a Mass>) -> Mass {
    let mut s = Sums::default();
    for m in all {
        let [xx, yy, zz, xy, yz, zx] = m.turn;
        let half = 0.5 * (xx + yy + zz);
        let (p, w) = (m.at, m.mass);
        s.add(&Sums { m: w, p: scale(p, w), q: [half - xx + w * p[0] * p[0], half - yy + w * p[1] * p[1], half - zz + w * p[2] * p[2],
            w * p[0] * p[1] - xy, w * p[1] * p[2] - yz, w * p[2] * p[0] - zx] }, 1.0);
    }
    s.mass()
}

/// What the recipe says some bones weigh.
struct Set { bones: Vec<usize>, density: Option<f64>, mass: Option<f64> }

fn read(recipe: &Recipe, a: &Asset) -> Result<(f64, Vec<Set>)> {
    let wrong = |at: String, what: String, received: Option<Value>, allowed: Value| err("recipe.invalidField", recipe.name(), format!("/physics{at}"), what, received, allowed);
    let v = recipe.get("physics");
    if !v.is_null() && !v.is_object() { return Err(wrong("".into(), format!("it is {v}"), Some(v.clone()), serde_json::json!({"type":"object"}))); }
    if !v["parts"].is_null() && !v["parts"].is_array() { return Err(wrong("/parts".into(), format!("it is {}", v["parts"]), v.get("parts").cloned(), serde_json::json!({"type":"array","minItems":0,"items":serde_json::json!({"type":"object"})}))); }
    let more = |v: &Value, at: &str| match v {
        Value::Null => Ok(None),
        v => match v.as_f64().filter(|x| *x > 0.0 && *x <= 1e9) { Some(x) => Ok(Some(x)), None => Err(wrong(at.into(), format!("it is {v}"), Some(v.clone()), serde_json::json!({"type":"number","exclusiveMinimum":0,"maximum":1e9}))) },
    };
    let mut sets: Vec<Set> = vec![];
    let mut named: HashMap<usize, usize> = HashMap::new();
    for (i, row) in j::arr(v, "parts").iter().enumerate() {
        let at = format!("/parts/{i}");
        let Some(on) = row["on"].as_str() else { return Err(wrong(format!("{at}/on"), "it names no part of the body".into(), row.get("on").cloned(), serde_json::json!({"type":"string"}))) };
        let bones = a.named(on);
        if bones.is_empty() {
            return Err(wrong(format!("{at}/on"), format!("no bone or limb is called {on:?}"), Some(serde_json::json!(on)), serde_json::json!({"description":"existing bone or limb name"})));
        }
        let (density, mass) = (more(&row["density"], &format!("{at}/density"))?, more(&row["mass"], &format!("{at}/mass"))?);
        if density.is_some() == mass.is_some() { return Err(wrong(at, "it needs a density or a mass, and not both".into(), Some(row.clone()), crate::sculpt::one_of_fields(&["density","mass"]))); }
        for b in &bones {
            if let Some(o) = named.insert(*b, i) { return Err(wrong(format!("{at}/on"), format!("{} is in parts/{o} as well", a.bones[*b].name), Some(serde_json::json!(on)), serde_json::json!({"description":"each bone assigned to exactly one part row"}))); }
        }
        sets.push(Set { bones, density, mass });
    }
    Ok((more(&v["density"], "/density")?.unwrap_or(DENSITY), sets))
}

struct Pieces {
    /// Which connected piece each triangle is of.
    of: Vec<usize>,
    closed: Vec<bool>,
    /// Edges where it was a guess which skins go together: the pieces that came of it, and the middle of the edge.
    guessed: Vec<(Vec<usize>, V3)>,
}

/// Which triangles make up one skin.
///
/// Two triangles are of one piece if they share an edge and pass it opposite ways. Points at the same place count as one,
/// but where several skins touch there, each is matched with its own first.
fn pieces(a: &Asset) -> Pieces {
    let mut same: HashMap<[u32; 3], u32> = HashMap::new();
    let of: Vec<u32> = a.positions.chunks_exact(3).enumerate().map(|(i, p)| *same.entry([p[0], p[1], p[2]].map(|x| (x + 0.0).to_bits())).or_insert(i as u32)).collect();
    let count = a.indices.len() / 3;
    let mut up: Vec<u32> = (0..count as u32).collect();
    fn top(up: &mut [u32], mut v: u32) -> u32 { while up[v as usize] != v { up[v as usize] = up[up[v as usize] as usize]; v = up[v as usize]; } v }
    let join = |up: &mut [u32], x: u32, y: u32| { let (p, q) = (top(up, x), top(up, y)); up[p.max(q) as usize] = p.min(q); };
    // Each side of a triangle: its edge by place, its edge by point, which way, and the triangle.
    let mut sides: Vec<([u32; 2], [u32; 2], bool, u32)> = Vec::with_capacity(3 * count);
    let flat = |f: &[u32]| { let f = [f[0], f[1], f[2]].map(|v| of[v as usize]); f[0] == f[1] || f[1] == f[2] || f[2] == f[0] };
    for (t, f) in a.indices.chunks_exact(3).enumerate().filter(|x| !flat(x.1)) {
        for k in 0..3 {
            let (x, y) = (f[k], f[(k + 1) % 3]);
            let (p, q) = (of[x as usize], of[y as usize]);
            sides.push(([p.min(q), p.max(q)], if p < q { [x, y] } else { [y, x] }, p < q, t as u32));
        }
    }
    sides.sort_unstable();
    // Takes out pairs that pass the edge opposite ways and are alike.
    fn pair(left: &mut Vec<(bool, u32)>, join: &mut dyn FnMut(u32, u32)) {
        let (on, back): (Vec<_>, Vec<_>) = left.iter().copied().partition(|x| x.0);
        for (x, y) in on.iter().zip(&back) { join(x.1, y.1); }
        let n = on.len().min(back.len());
        *left = on[n..].iter().chain(&back[n..]).copied().collect();
    }
    // One each way is certain. The rest wait until all of those are known.
    let mut later: Vec<([u32; 2], Vec<(bool, u32)>)> = vec![];
    for edge in sides.chunk_by(|a, b| a.0 == b.0) {
        let mut left: Vec<(bool, u32)> = vec![];
        for own in edge.chunk_by(|a, b| a.1 == b.1) {
            let mut l: Vec<_> = own.iter().map(|x| (x.2, x.3)).collect();
            if l.len() == 2 { pair(&mut l, &mut |x, y| join(&mut up, x, y)); }
            left.extend(l);
        }
        if left.len() == 2 { pair(&mut left, &mut |x, y| join(&mut up, x, y)); }
        if !left.is_empty() { later.push((edge[0].0, left)); }
    }
    // Where more than two skins meet at an edge, those already known to be of one piece go together. That can leave one
    // each way, which are then of one piece too, and settle another edge.
    loop {
        let before = later.len();
        later.retain_mut(|(_, left)| {
            let mut by: std::collections::BTreeMap<u32, Vec<(bool, u32)>> = Default::default();
            for (way, t) in left.drain(..) { by.entry(top(&mut up, t)).or_default().push((way, t)); }
            for (_, mut l) in by { pair(&mut l, &mut |_, _| ()); left.extend(l); }
            if left.len() == 2 { pair(left, &mut |x, y| join(&mut up, x, y)); }
            !left.is_empty()
        });
        if later.len() == before { break; }
    }
    let mut loose: Vec<u32> = vec![];
    let mut guesses = vec![];
    for (edge, mut left) in later {
        let all: Vec<u32> = left.iter().map(|x| x.1).collect();
        pair(&mut left, &mut |x, y| join(&mut up, x, y));
        if left.len() < all.len() { guesses.push((edge, all)); }
        loose.extend(left.iter().map(|x| x.1));
    }
    let (mut number, mut closed) = (HashMap::<u32, usize>::new(), vec![]);
    let piece: Vec<usize> = (0..count as u32).map(|t| { let t = top(&mut up, t); *number.entry(t).or_insert_with(|| { closed.push(true); closed.len() - 1 }) }).collect();
    for t in loose { closed[piece[t as usize]] = false; }
    let guessed = guesses.into_iter().map(|(edge, all)| {
        let mut p: Vec<usize> = all.iter().map(|t| piece[*t as usize]).collect();
        p.sort_unstable();
        p.dedup();
        (p, [0, 1, 2].map(|k| edge.iter().map(|v| a.positions[3 * *v as usize + k] as f64).sum::<f64>() / 2.0))
    }).collect();
    Pieces { of: piece, closed, guessed }
}

/// `s` is how many metres a unit is, and `across` how many columns go across the longest side. The rest pose is
/// measured, with its feet on the ground.
pub fn masses(a: &Asset, recipe: &Recipe, s: f64, across: usize) -> Result<Masses> { within(a, recipe, s, across, MOST, pieces(a)) }

fn within(a: &Asset, recipe: &Recipe, s: f64, across: usize, most: [usize; 3], found: Pieces) -> Result<Masses> {
    let (density, sets) = read(recipe, a)?;
    let Pieces { of: piece, closed, guessed } = found;
    // For each piece that is in doubt: edges, columns and a place.
    let mut unsure: std::collections::BTreeMap<usize, (usize, usize, V3)> = Default::default();
    let at = |v: u32| [0, 1, 2].map(|k| a.positions[3 * v as usize + k] as f64);
    let mut open: Vec<(String, f64)> = vec![];
    let mut unshut = std::collections::BTreeSet::new();
    for (f, _) in a.indices.chunks_exact(3).zip(&piece).filter(|x| !closed[*x.1]) {
        for c in f.iter().flat_map(|v| 4 * *v as usize..4 * *v as usize + 4) { if a.skin_weight[c] > 0.0 { unshut.insert(a.skin_index[c] as usize); } }
        let [x, y, z] = [f[0], f[1], f[2]].map(at);
        let name = a.region.get(f[0] as usize).and_then(|r| a.regions.get(*r as usize)).cloned().unwrap_or_default();
        let area = 0.5 * len(cross(sub(y, x), sub(z, x))) * s * s;
        match open.iter_mut().find(|o| o.0 == name) { Some(o) => o.1 += area, None => open.push((name, area)) }
    }
    let (lo, hi) = a.bounds();
    let h = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max) / across as f64;
    // For each bone, and the part of it that every other column has.
    let mut bones = vec![(Sums::default(), 0.0); a.bones.len()];
    if h > 0.0 && h.is_finite() {
        let too = |stage: &str, what: &str, n: usize, limit: usize| err("mass.tooMuch", recipe.name(), "/physics".into(), format!("weighing this creature takes {n} {what}"),
            Some(json!({"work":n,"stage":stage,"columns":across})), json!({"properties":{"work":{"type":"integer","maximum":limit}}}));
        let wide = [(((hi[0] - lo[0]) / h).ceil() as usize).max(1), (((hi[2] - lo[2]) / h).ceil() as usize).max(1)];
        let step = [(hi[0] - lo[0]) / wide[0] as f64, (hi[2] - lo[2]) / wide[1] as f64];
        let shut: Vec<([V3; 3], u32)> = a.indices.chunks_exact(3).zip(&piece).filter(|x| closed[*x.1]).map(|(f, p)| ([f[0], f[1], f[2]].map(at), *p as u32)).collect();
        // The columns that a triangle can cross.
        let box_of = |t: &[V3; 3]| [0, 1].map(|c| {
            let k = 2 * c;
            let (a, b) = (t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min), t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
            let cell = |x: f64| (((x - lo[k]) / step[c]).floor().max(0.0) as usize).min(wide[c] - 1);
            cell(a)..cell(b) + 1
        });
        let looks: usize = shut.iter().map(|(t, _)| { let [i, k] = box_of(t); i.len() * k.len() }).sum();
        if looks > most[0] { return Err(too("columnVisits","looks at a column", looks, most[0])); }
        // Where each closed skin crosses each upright column, and which way.
        let cross_all = |see: &mut dyn FnMut(usize, f64, bool, u32)| for (t, p) in &shut {
            // From above: which side of an edge a column is on. The triangles of an edge work it out from the same end, and a column
            // right on it is taken to be a hair further on in x, and less in z. So it goes through one of them, however the skin is cut.
            let side = |i: usize, k: usize, x: f64, z: f64| {
                let (i, k, by) = if t[i] < t[k] { (i, k, 1.0) } else { (k, i, -1.0) };
                let (dx, dz) = (t[k][0] - t[i][0], t[k][2] - t[i][2]);
                let w = dx * (z - t[i][2]) - dz * (x - t[i][0]);
                (by * w, by * if w != 0.0 { w } else if dz != 0.0 { -dz } else { dx })
            };
            let [is, ks] = box_of(t);
            for i in is { for k in ks.clone() {
                let (x, z) = (lo[0] + (i as f64 + 0.5) * step[0], lo[2] + (k as f64 + 0.5) * step[1]);
                let w = [side(1, 2, x, z), side(2, 0, x, z), side(0, 1, x, z)];
                if w.iter().any(|w| w.1 == 0.0) || (w[0].1 > 0.0) != (w[1].1 > 0.0) || (w[1].1 > 0.0) != (w[2].1 > 0.0) { continue; }
                let all: f64 = w.iter().map(|w| w.0).sum();
                if all == 0.0 { continue; }
                see(i * wide[1] + k, (w[0].0 * t[0][1] + w[1].0 * t[1][1] + w[2].0 * t[2][1]) / all, w[0].1 > 0.0, *p);
            } }
        };
        // Counted first, so that what is too much is never put in memory.
        let mut from = vec![0usize; wide[0] * wide[1] + 1];
        cross_all(&mut |c, _, _, _| from[c + 1] += 1);
        for c in 1..from.len() { from[c] += from[c - 1]; }
        let hits = from[from.len() - 1];
        if hits > most[1] { return Err(too("surfaceCrossings","crossings of its skin", hits, most[1])); }
        let mut all = vec![(0.0, 0u32, false); hits];
        let mut next = from.clone();
        cross_all(&mut |c, y, up, p| { all[next[c]] = (y, p, up); next[c] += 1; });
        let mut columns: Vec<&mut [(f64, u32, bool)]> = vec![];
        let mut left = &mut all[..];
        for w in from.windows(2) { let (a, b) = left.split_at_mut(w[1] - w[0]); columns.push(a); left = b; }
        columns.par_iter_mut().for_each(|c| c.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))));
        // Whether a column is inside something once it is past its first crossings, with how often of each piece.
        fn pass(hit: &(f64, u32, bool), inside: &mut [i32], of: &mut usize) {
            let n = &mut inside[hit.1 as usize];
            let was = *n != 0;
            *n += if hit.2 { 1 } else { -1 };
            match (was, *n != 0) { (false, true) => *of += 1, (true, false) => *of -= 1, _ => {} }
        }
        // The stretches of a column with anything in them, however many skins that is, and the crossing each starts at.
        let stretches = |hits: &[(f64, u32, bool)], inside: &mut [i32], see: &mut dyn FnMut(usize, f64, f64)| {
            let (mut of, mut start) = (0, 0);
            for (i, h) in hits.iter().enumerate() {
                if of == 0 { start = i; }
                pass(h, inside, &mut of);
                if of == 0 && h.0 > hits[start].0 { see(start, hits[start].0, h.0); }
            }
            for h in hits { inside[h.1 as usize] = 0; }
        };
        // A guess matters only where one way of putting the skins together leaves a gap and another fills it. However they
        // are put together, they add up to the same number of times inside, so that is where the number is 0 between them.
        if !guessed.is_empty() {
            let mut group: Vec<usize> = (0..closed.len()).collect();
            fn top(g: &[usize], mut p: usize) -> usize { while g[p] != p { p = g[p]; } p }
            for (ps, _) in &guessed { for p in ps { let (x, y) = (top(&group, ps[0]), top(&group, *p)); group[x.max(y)] = x.min(y); } }
            let some: std::collections::BTreeSet<usize> = guessed.iter().flat_map(|g| g.0.iter().copied()).collect();
            let mut gaps = std::collections::BTreeSet::new();
            for hits in &columns {
                let mut now: HashMap<usize, (f64, i32)> = HashMap::new();
                for hit in hits.iter().filter(|x| some.contains(&(x.1 as usize))) {
                    let g = top(&group, hit.1 as usize);
                    let n = now.entry(g).or_insert((hit.0, 0));
                    if n.1 == 0 && hit.0 - n.0 > 1e-6 * h { gaps.insert(g); }
                    *n = (hit.0, n.1 + if hit.2 { 1 } else { -1 });
                }
            }
            for (ps, at) in &guessed { if gaps.contains(&top(&group, ps[0])) { for p in ps { unsure.entry(*p).or_insert((0, 0, *at)).0 += 1; } } }
        }
        // Pieces that a column goes into and never comes out of.
        for (c, hits) in columns.iter().enumerate() {
            let mut inside: Vec<(u32, i32)> = vec![];
            if hits.is_empty() { continue; }
            let mut by: Vec<(u32, i32)> = hits.iter().map(|h| (h.1, if h.2 { 1 } else { -1 })).collect();
            by.sort_unstable_by_key(|x| x.0);
            for (p, n) in by { match inside.last_mut() { Some(l) if l.0 == p => l.1 += n, _ => inside.push((p, n)) } }
            for (p, _) in inside.into_iter().filter(|x| x.1 != 0) {
                let at = [lo[0] + ((c / wide[1]) as f64 + 0.5) * step[0], hits[0].0, lo[2] + ((c % wide[1]) as f64 + 0.5) * step[1]];
                unsure.entry(p as usize).or_insert((0, 0, at)).1 += 1;
            }
        }
        let cut = |y0: f64, y1: f64| ((y1 - y0) / h).ceil().max(1.0) as usize;
        let steps: usize = columns.par_chunks(1024).map(|cs| { let (mut n, mut inside) = (0, vec![0; closed.len()]); for c in cs { stretches(c, &mut inside, &mut |_, a, b| n += cut(a, b)); } n }).sum();
        if steps > most[2] { return Err(too("columnPieces","pieces of columns", steps, most[2])); }
        let near = Bvh::new(&a.positions, &a.indices);
        // Which bones the skin nearest to a place goes with, of the pieces that it is inside of.
        let owners = |p: V3, inside: &[i32]| -> [(usize, f64); 12] {
            let mut out = [(0, 0.0); 12];
            if let Some(hit) = near.closest(p, f64::INFINITY, |f, _| inside[piece[f]] != 0) {
                let f = near.face(hit.face);
                let [x, y, z] = f.map(at);
                let n = cross(sub(y, x), sub(z, x));
                let part = |a: V3, b: V3| (dot(cross(sub(a, hit.point), sub(b, hit.point)), n) / dot(n, n).max(1e-300)).clamp(0.0, 1.0);
                let w = [part(y, z), part(z, x), part(x, y)];
                let all = w.iter().sum::<f64>().max(1e-12);
                for i in 0..3 { for k in 0..4 { let c = 4 * f[i] as usize + k; out[4 * i + k] = (a.skin_index[c] as usize, w[i] / all * a.skin_weight[c] as f64); } }
            }
            out
        };
        // In lots of a fixed size, added up in order, so that the last digit doesn't depend on the machine.
        let parts: Vec<Vec<(Sums, f64)>> = columns.par_chunks(1024).enumerate().map(|(lot, cs)| {
            let (mut sums, mut inside, mut runs) = (vec![(Sums::default(), 0.0); a.bones.len()], vec![0; closed.len()], vec![]);
            for (c, hits) in cs.iter().enumerate() {
                let c = 1024 * lot + c;
                let (i, k) = (c / wide[1], c % wide[1]);
                let (x, z) = (lo[0] + (i as f64 + 0.5) * step[0], lo[2] + (k as f64 + 0.5) * step[1]);
                runs.clear();
                stretches(hits, &mut inside, &mut |i, y0, y1| runs.push((i, y0, y1)));
                for &(start, y0, y1) in &runs {
                    let (n, mut next, mut of) = (cut(y0, y1), start, 0);
                    for j in 0..n {
                        let p = [x, y0 + (j as f64 + 0.5) * (y1 - y0) / n as f64, z];
                        while next < hits.len() && hits[next].0 <= p[1] { pass(&hits[next], &mut inside, &mut of); next += 1; }
                        let block = Sums::block(p, [step[0], (y1 - y0) / n as f64, step[1]]);
                        for (b, w) in owners(p, &inside) { if w > 0.0 { sums[b].0.add(&block, w); if (i + k) % 2 == 0 { sums[b].1 += w * block.m; } } }
                    }
                    for h in &hits[start..next] { inside[h.1 as usize] = 0; }
                }
            }
            sums
        }).collect();
        for p in &parts { for (b, o) in bones.iter_mut().zip(p) { b.0.add(&o.0, 1.0); b.1 += o.1; } }
    }
    for (i, set) in sets.iter().enumerate() {
        if set.bones.iter().all(|b| bones[*b].0.m <= 0.0) {
            return Err(err("recipe.invalidField", recipe.name(), format!("/physics/parts/{i}/on"), "no closed skin was measured there, so there is nothing to weigh".into(), Some(serde_json::json!(set.bones.iter().map(|i| &a.bones[*i].name).collect::<Vec<_>>())), serde_json::json!({"description":"at least one bone has measured closed skin"})));
        }
    }
    let volume = bones.iter().map(|(b, half)| (b.m * s * s * s, if b.m > 0.0 { (2.0 * half / b.m - 1.0).abs() * 2.0 } else { 0.0 })).collect();
    // Volumes in units become kilograms and metres.
    let mut dense = vec![density; bones.len()];
    for set in &sets {
        let of = match (set.density, set.mass) {
            (Some(d), _) => d,
            (_, Some(m)) => { let v: f64 = set.bones.iter().map(|b| bones[*b].0.m).sum(); m / (v * s * s * s) }
            _ => unreachable!(),
        };
        for b in &set.bones { dense[*b] = of; }
    }
    let bones = bones.iter().zip(&dense).map(|((b, _), d)| {
        let m = b.mass();
        let k = d * s * s * s;
        Mass { mass: m.mass * k, at: scale(m.at, s), turn: m.turn.map(|x| x * k * s * s) }
    }).collect();
    let mut on: std::collections::BTreeMap<usize, std::collections::BTreeSet<usize>> = Default::default();
    if !unsure.is_empty() {
        for (f, p) in a.indices.chunks_exact(3).zip(&piece).filter(|x| unsure.contains_key(x.1)) {
            for c in f.iter().flat_map(|v| 4 * *v as usize..4 * *v as usize + 4) { if a.skin_weight[c] > 0.0 { on.entry(*p).or_default().insert(a.skin_index[c] as usize); } }
        }
    }
    let mut doubts: Vec<Doubt> = vec![];
    for (p, (edges, columns, at)) in unsure {
        let bones: Vec<usize> = on.remove(&p).unwrap_or_default().into_iter().collect();
        // An edge between two pieces is a doubt about both, and is told of once for each set of bones.
        match doubts.iter_mut().find(|d| d.bones == bones) { Some(d) => { d.edges = d.edges.max(edges); d.columns += columns; } None => doubts.push(Doubt { bones, edges, columns, at }) }
    }
    for b in sets.iter().filter(|s| s.mass.is_some()).flat_map(|s| &s.bones) { unshut.remove(b); }
    Ok(Masses { bones, open, volume, cell: h * s, doubts, unshut })
}

impl Asset {
    /// The bones that a name means: a bone, both sides of one, or all of a limb's.
    pub fn named(&self, name: &str) -> Vec<usize> {
        let mut bones: Vec<usize> = self.layout.limbs.iter().filter(|(_, l)| l.uid == name || format!("{}{}", l.uid, l.suffix) == name)
            .flat_map(|(_, l)| l.bones.iter().filter_map(|b| self.bone_index.get(b).copied())).collect();
        if bones.is_empty() { bones.extend(["", "_L", "_R"].iter().filter_map(|s| self.bone_index.get(&format!("{name}{s}")))); }
        bones.sort_unstable();
        bones.dedup();
        bones
    }
}

/// For an agent: what each bone weighs, and what all that hangs on it does.
pub fn report(a: &Asset, recipe: &Recipe, s: f64, across: usize) -> Result<Value> {
    let m = masses(a, recipe, s, across)?;
    let r = |x: f64| round_sig(x, 4);
    let units = |p: V3| scale(p, 1.0 / s).map(|x| round_dp(x, 4));
    let below = |b: usize| (0..a.bones.len()).filter(move |x| std::iter::successors(Some(*x), |x| a.bones[*x].parent).any(|x| x == b));
    let all = together(&m.bones);
    let rows: Vec<Value> = a.bones.iter().enumerate().filter_map(|(i, b)| {
        let hangs = together(below(i).map(|x| &m.bones[x]));
        if hangs.mass <= 0.0 { return None; }
        let own = &m.bones[i];
        let mut row = json!({"bone": b.name, "kg": r(own.mass), "withAllBelowKg": r(hangs.mass)});
        if m.doubts.iter().any(|d| d.bones.contains(&i)) { row["unreliable"] = json!(true); }
        if own.mass > 0.0 {
            let (v, spread) = m.volume[i];
            row["centre"] = json!(units(own.at));
            row["inertia"] = json!(own.turn.map(r));
            row["volumeM3"] = json!(r(v));
            row["density"] = json!(r(own.mass / v));
            row["spread"] = json!(round_dp(spread, 3));
        }
        // By as much as its centre is off to the side.
        let off = sub(hangs.at, scale(b.rest, s));
        if b.parent.is_some() { row["weightTurnsNm"] = json!(r(9.81 * hangs.mass * hypot2(off[0], off[2]))); }
        Some(row)
    }).collect();
    let none: Vec<&str> = a.bones.iter().zip(&m.bones).filter(|x| x.1.mass <= 0.0).map(|x| x.0.name.as_str()).collect();
    let mut out = json!({"kg": r(all.mass), "centre": units(all.at), "inertia": all.turn.map(r), "metersPerUnit": s, "columns": across, "columnM": r(m.cell), "bones": rows, "weighNothing": none,
        "note": "An estimate for the rest pose. The volume is measured, the density is what physics says or water's, and flesh is shared out by the nearest skin. centre is in recipe units with the feet on the ground. inertia is about the centre: xx, yy, zz, xy, yz, zx. spread is how far two halves of the columns differ on a part."});
    if !m.open.is_empty() { out["notCounted"] = json!(m.open.iter().map(|(n, x)| json!({"region": n, "areaM2": r(*x), "why": "its skin is not closed, so what is inside it isn't known"})).collect::<Vec<_>>()); }
    if !m.doubts.is_empty() { out["unreliable"] = json!(m.doubts.iter().map(|d| {
        let why: Vec<String> = [(d.edges, "edges where several skins meet and nothing says which belong together"), (d.columns, "columns that go into the skin and never come out")]
            .iter().filter(|x| x.0 > 0).map(|(n, w)| format!("{n} {w}")).collect();
        json!({"bones": d.bones.iter().map(|b| a.bones[*b].name.as_str()).collect::<Vec<_>>(), "at": d.at.map(|x| round_dp(x, 4)), "edges":d.edges,"columns":d.columns,"why": why.join(", and ")})
    }).collect::<Vec<_>>()); }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A creature whose skin is only these boxes, each by its middle, size and bone.
    fn boxes(list: &[(V3, V3, u16)]) -> (Asset, Recipe) {
        let r = Recipe::from_value(serde_json::from_str(include_str!("../../gb-tools/tests/fixtures/bodies/walker.json")).unwrap()).unwrap();
        let mut a = crate::asset::draft(&r).unwrap();
        for (c, size, bone) in list {
            let first = a.vertex_count() as u32;
            for i in 0..8 { a.positions.extend((0..3).map(|k| (c[k] + size[k] * (((i >> k) & 1) as f64 - 0.5)) as f32)); a.skin_index.extend([*bone, 0, 0, 0]); a.skin_weight.extend([1.0, 0.0, 0.0, 0.0]); a.region.push(0); }
            a.indices.extend([0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5].map(|i| first + i));
        }
        a.report = json!({});
        (a, r)
    }
    fn near(a: f64, b: f64, by: f64) { assert!((a - b).abs() <= by * b.abs().max(1e-9), "{a} is not {b}"); }

    #[test]
    fn a_block_weighs_and_turns_as_the_formula_says() {
        let (a, r) = boxes(&[([0.3, 1.0, -0.2], [0.2, 0.5, 0.3], 3)]);
        let m = masses(&a, &r, 2.0, COLUMNS).unwrap();
        assert!(m.open.is_empty() && m.bones.iter().enumerate().all(|(i, b)| (b.mass > 0.0) == (i == 3)));
        let (b, size) = (m.bones[3], [0.4, 1.0, 0.6]);
        near(b.mass, 240.0, 1e-5);
        for (k, want) in [0.6, 2.0, -0.4].iter().enumerate() { near(b.at[k], *want, 1e-5); }
        for k in 0..3 { near(b.turn[k], 20.0 * (size[(k + 1) % 3] * size[(k + 1) % 3] + size[(k + 2) % 3] * size[(k + 2) % 3]), 1e-4); assert!(b.turn[3 + k].abs() < 1e-3); }
    }

    #[test]
    fn what_two_share_counts_once_and_the_halves_make_the_whole() {
        // One half in the other, one inside it, and one beside it.
        let (a, r) = boxes(&[([0.0, 0.5, 0.0], [0.4, 0.4, 0.4], 2), ([0.2, 0.5, 0.0], [0.4, 0.4, 0.4], 3), ([0.0, 0.5, 0.0], [0.1, 0.1, 0.1], 4), ([0.6, 0.5, 0.0], [0.4, 0.4, 0.4], 5)]);
        let m = masses(&a, &r, 1.0, COLUMNS).unwrap();
        let all = together(&m.bones);
        near(all.mass, 1000.0 * 1.0 * 0.4 * 0.4, 1e-3);
        near(all.at[0], 0.3, 1e-3);
        near(all.turn[1], all.mass / 12.0 * (1.0 + 0.16), 2e-3);
        near(all.turn[0], all.mass / 12.0 * 0.32, 2e-3);
    }

    #[test]
    fn an_open_skin_holds_nothing_and_is_listed() {
        let (mut a, r) = boxes(&[([0.0, 0.5, 0.0], [0.4, 0.4, 0.4], 2), ([1.0, 0.5, 0.0], [0.2, 0.2, 0.2], 3)]);
        let n = a.indices.len();
        a.indices.truncate(n - 3);
        let m = masses(&a, &r, 1.0, COLUMNS).unwrap();
        // The box doesn't end on the edge of a column.
        near(together(&m.bones).mass, 64.0, 1e-2);
        assert!(m.open.len() == 1);
        near(m.open[0].1, 6.0 * 0.04 - 0.02, 1e-4);
    }

    /// A block whose top and bottom are cut into triangles along different corners, with columns that meet every cut.
    #[test]
    fn a_column_right_on_an_edge_goes_through_one_triangle() {
        let (mut a, r) = boxes(&[([0.0, 0.5, 0.0], [1.0, 1.0, 1.0], 2)]);
        let m = |a: &Asset, n: usize| together(&masses(a, &r, 1.0, n).unwrap().bones);
        for n in [20, 21, 240] {
            let own = m(&a, n);
            near(own.mass, 1000.0, 1e-9);
            near(own.turn[1], 1000.0 / 6.0, 1e-9);
        }
        // The top's two triangles along its other corners, and every triangle the other way round.
        let quad: Vec<usize> = (0..12).filter(|t| a.indices[3 * t..3 * t + 3].iter().all(|v| (v >> 1) & 1 == 1)).collect();
        assert_eq!(quad.len(), 2);
        let was = a.indices.clone();
        for (t, f) in quad.iter().zip([[2u32, 6, 7], [2, 7, 3]]) { a.indices[3 * t..3 * t + 3].copy_from_slice(&f); }
        assert!(a.indices != was && masses(&a, &r, 1.0, 20).unwrap().open.is_empty());
        for n in [20, 21, 240] { near(m(&a, n).mass, 1000.0, 1e-9); }
        for f in a.indices.chunks_exact_mut(3) { f.swap(1, 2); }
        near(m(&a, 20).mass, 1000.0, 1e-9);
    }

    #[test]
    fn skins_that_touch_are_told_apart() {
        // A sheet on one edge of a block, at the same points, and a block on another's face.
        let (mut a, r) = boxes(&[([0.0, 0.5, 0.0], [0.4, 0.4, 0.4], 2), ([0.4, 0.5, 0.0], [0.4, 0.4, 0.4], 3)]);
        let first = a.vertex_count() as u32;
        for p in [0, 1] { let p: Vec<f32> = a.positions[3 * p..3 * p + 3].to_vec(); a.positions.extend(p); }
        a.positions.extend([0.0, 0.0, -0.9]);
        for _ in 0..3 { a.skin_index.extend([4, 0, 0, 0]); a.skin_weight.extend([1.0, 0.0, 0.0, 0.0]); a.region.push(0); }
        a.indices.extend([first, first + 1, first + 2]);
        let m = masses(&a, &r, 1.0, COLUMNS).unwrap();
        near(m.bones[2].mass, 64.0, 1e-2);
        near(m.bones[3].mass, 64.0, 1e-2);
        assert!(m.open.len() == 1 && m.bones[4].mass == 0.0, "{:?}", m.open);
        assert!(m.unshut.contains(&4) && m.known(&a, 4).is_err());
        // One the other way round in another still adds nothing where they overlap.
        let (mut a, r) = boxes(&[([0.0, 0.5, 0.0], [0.4, 0.4, 0.4], 2), ([0.2, 0.5, 0.0], [0.4, 0.4, 0.4], 3)]);
        for f in a.indices[36..].chunks_exact_mut(3) { f.swap(1, 2); }
        near(together(&masses(&a, &r, 1.0, COLUMNS).unwrap().bones).mass, 96.0, 1e-2);
    }

    #[test]
    fn many_skins_are_weighed_and_too_many_are_refused_first() {
        let list: Vec<(V3, V3, u16)> = (0..4000).map(|i| ([0.0, 0.5, 0.0], [0.4 + 1e-4 * i as f64; 3], 2)).collect();
        let (a, r) = boxes(&list);
        let e = masses(&a, &r, 1.0, COLUMNS).err().unwrap();
        let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("mass.tooMuch","/physics"));
        let actual=d.received.as_ref().unwrap();
        assert_eq!(actual["columns"],json!(240));
        assert!(actual["work"].as_u64().unwrap()>d.allowed["properties"]["work"]["maximum"].as_u64().unwrap());
        near(together(&masses(&a, &r, 1.0, 20).unwrap().bones).mass, 1000.0 * 0.7999f64.powi(3), 0.02);
        for (k, stage) in ["columnVisits", "surfaceCrossings", "columnPieces"].iter().enumerate() {
            let mut most = MOST;
            most[k] = 100;
            let e=within(&a, &r, 1.0, 20, most, pieces(&a)).err().unwrap();
            let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),("mass.tooMuch","/physics"));
            let actual=d.received.as_ref().unwrap();
            assert_eq!(actual["stage"],json!(stage));
            assert_eq!(actual["columns"],json!(20));
            assert!(actual["work"].as_u64().unwrap()>100);
            assert_eq!(d.allowed["properties"]["work"]["maximum"],json!(100));
        }
    }

    #[test]
    fn a_solver_gets_only_what_it_can_use() {
        let (a, r) = boxes(&[([0.3, 1.0, -0.2], [0.2, 0.5, 0.3], 3)]);
        let mut m = masses(&a, &r, 2.0, COLUMNS).unwrap();
        let b = m.body(&a, 3, 2.0).unwrap();
        for k in 0..3 { near(b.at[k] + 2.0 * a.bones[3].rest[k], [0.6, 2.0, -0.4][k], 1e-5); }
        assert!(b.turn == m.bones[3].turn && m.bones[4].mass == 0.0 && m.body(&a, 4, 2.0).is_err());
        for bad in [[1.0, 1.0, 3.0, 0.0, 0.0, 0.0], [1.0, 1.0, 1.0, 2.0, 0.0, 0.0], [f64::NAN; 6], [0.0; 6]] { m.bones[3].turn = bad; assert!(m.body(&a, 3, 2.0).is_err(), "{bad:?}"); }
        for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0] { m.bones[3] = Mass { mass: bad, ..together(&[Mass { mass: 1.0, at: [0.0; 3], turn: [1.0, 1.0, 1.0, 0.0, 0.0, 0.0] }]) }; assert!(m.body(&a, 3, 2.0).is_err(), "{bad}"); }
    }

    /// Four tents over one square: two thin shells with a gap, or one in the other. The mesh doesn't say.
    #[test]
    fn a_skin_that_can_be_read_two_ways_is_said_to_be_a_guess() {
        let (mut a, r) = boxes(&[([2.0, 0.5, 0.0], [0.4, 0.4, 0.4], 3)]);
        let clear = masses(&a, &r, 1.0, 60).unwrap();
        assert!(clear.doubts.is_empty() && clear.body(&a, 3, 1.0).is_ok());
        let first = a.vertex_count() as u32;
        let points = [[-0.5, 0.0, -0.5], [0.5, 0.0, -0.5], [0.5, 0.0, 0.5], [-0.5, 0.0, 0.5], [0.0, 0.2, 0.0], [0.0, 0.4, 0.0], [0.0, 0.6, 0.0], [0.0, 0.8, 0.0]];
        for p in points { a.positions.extend(p.map(|x| x as f32)); a.skin_index.extend([2, 0, 0, 0]); a.skin_weight.extend([1.0, 0.0, 0.0, 0.0]); a.region.push(0); }
        for tip in 0..4u32 { for k in 0..4u32 { let (x, y) = (k, (k + 1) % 4); let f = if tip % 2 == 0 { [x, y, 4 + tip] } else { [y, x, 4 + tip] }; a.indices.extend(f.map(|v| first + v)); } }
        let m = masses(&a, &r, 1.0, 60).unwrap();
        assert!(m.doubts.len() == 1 && m.doubts[0].bones == [2] && m.doubts[0].edges == 4 && m.doubts[0].columns == 0, "{:?}", m.doubts);
        assert!(m.body(&a, 2, 1.0).is_err() && m.body(&a, 3, 1.0).is_ok());
        let said = report(&a, &r, 1.0, 60).unwrap();
        assert!(said["unreliable"][0]["bones"][0] == a.bones[2].name.as_str() && said["unreliable"][0]["edges"] == json!(4) && said["unreliable"][0]["columns"] == json!(0), "{said}");
        assert!(said["unreliable"][0].get("at").is_some() && said["unreliable"][0].get("fix").is_none());
        // Two of them alone make one shell, with nothing to guess.
        a.indices.truncate(36 + 24);
        assert!(masses(&a, &r, 1.0, 60).unwrap().doubts.is_empty());
    }

    /// Blocks that share the points of an edge or a face, as skins that merely touch.
    #[test]
    fn blocks_that_share_points_are_no_guess() {
        let (mut a, r) = boxes(&[([0.0, 0.5, 0.0], [0.4, 0.4, 0.4], 2), ([0.4, 0.5, 0.4], [0.4, 0.4, 0.4], 3), ([0.0, 0.5, -0.4], [0.4, 0.4, 0.4], 4)]);
        let same = |a: &Asset, v: u32| (0..v).find(|o| (0..3).all(|k| (a.positions[3 * *o as usize + k] - a.positions[3 * v as usize + k]).abs() < 1e-5)).unwrap_or(v);
        let to: Vec<u32> = a.indices.iter().map(|v| same(&a, *v)).collect();
        assert_ne!(to, a.indices);
        a.indices = to;
        let m = masses(&a, &r, 1.0, 60).unwrap();
        assert!(m.doubts.is_empty() && m.open.is_empty(), "{:?} {:?}", m.doubts, m.open);
        near(together(&m.bones).mass, 192.0, 0.03);
        // The same with one of the two shared faces cut along its other corners.
        let face: Vec<usize> = (0..12).filter(|t| (0..3).all(|k| (a.positions[3 * a.indices[3 * t + k] as usize + 2] + 0.2).abs() < 1e-5)).collect();
        let [x, y, z] = [0, 1, 2].map(|k| a.indices[3 * face[0] + k]);
        let w = (0..3).map(|k| a.indices[3 * face[1] + k]).find(|v| ![x, y, z].contains(v)).unwrap();
        // The corner of the first that the second doesn't have, and the two after it in turn.
        let own = [x, y, z].iter().position(|v| (0..3).all(|k| a.indices[3 * face[1] + k] != *v)).unwrap();
        let [p, q, s] = [0, 1, 2].map(|k| [x, y, z][(own + k) % 3]);
        a.indices[3 * face[0]..3 * face[0] + 3].copy_from_slice(&[p, q, w]);
        a.indices[3 * face[1]..3 * face[1] + 3].copy_from_slice(&[p, w, s]);
        let m = masses(&a, &r, 1.0, 60).unwrap();
        assert!(m.doubts.is_empty() && m.open.is_empty(), "{:?} {:?}", m.doubts, m.open);
        near(together(&m.bones).mass, 192.0, 0.03);
    }

    #[test]
    fn a_column_that_never_comes_out_is_reported() {
        let (mut a, r) = boxes(&[([0.0, 0.5, 0.0], [0.4, 0.4, 0.4], 2), ([1.0, 0.5, 0.0], [0.4, 0.4, 0.4], 3)]);
        // One of the first block's top triangles is missing, but it is taken to be closed.
        let t = (0..12).find(|t| a.indices[3 * t..3 * t + 3].iter().all(|v| (v >> 1) & 1 == 1)).unwrap();
        a.indices.drain(3 * t..3 * t + 3);
        let found = Pieces { closed: vec![true; 2], ..pieces(&a) };
        let m = within(&a, &r, 1.0, 60, MOST, found).unwrap();
        assert!(m.doubts.len() == 1 && m.doubts[0].bones == [2] && m.doubts[0].edges == 0 && m.doubts[0].columns > 10, "{:?}", m.doubts);
        assert!(m.body(&a, 2, 1.0).is_err() && m.body(&a, 3, 1.0).is_ok());
    }
}

// BEGIN RESULT FACTS
/// Field meanings for the command’s emitted report.
pub fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "rig mass" => &[
            ("notCounted", "Excluded open skin regions: area in m² and why their enclosed volume could not be measured."),
            ("unreliable", "Approximate mass estimate when a shared skin edge has ambiguous ownership or a sampled column enters but does not exit. Lists affected bones, one location in recipe units, ambiguous edge and column counts, and cause; a bone row is flagged true."),
            ("volumeM3", "Measured enclosed volume assigned to this bone, in m³."),
            ("weighNothing", "Bones assigned zero own mass. Descendants may still have mass."),
            ("weightTurnsNm", "Magnitude of gravitational torque from the bone and all descendants about its joint, in N·m. Ignores external support; no torque direction."),
            ("withAllBelowKg", "Mass of this bone and every descendant, in kg."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
