//! Finds the smallest smooth change to some joints over time that keeps a list
//! of wants: things that must stay at or above zero, or at zero.
//!
//! The change is a few keys a joint, so what is found is what the author edits.
//! Each round takes what the skin says as a straight line in the keys, and solves
//! for the least change that keeps it all. What the bones alone can say, like a
//! planted foot or a joint limit, is cheap to ask, so it is settled exactly in
//! each round. Then the skin is measured again. A round that makes the whole worse
//! is tried again with a shorter step.
use crate::correct::Curve;
use std::collections::{BTreeMap, HashMap};

/// What a want is about. Contact gives way when it can't be had together with the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind { Contact, Guard }

/// One want at one time. `have` is in units of what is close enough, and `gain`
/// is how it changes with each turn there, in radians.
#[derive(Clone, Debug)]
pub struct Want { pub t: f64, pub kind: Kind, pub equal: bool, pub have: f64, pub gain: Vec<(usize, f64)>, pub label: usize }

impl Want { pub fn short(&self) -> f64 { if self.equal { self.have.abs() } else { (-self.have).max(0.0) } } }

/// The keys that may change: times, and which are held at nothing.
pub struct Plan { pub times: Vec<f64>, pub round: bool, pub ends: [bool; 2], /// How dear it is to turn each.
    pub weight: Vec<f64>, /// How fast the change of each may go, in radians a second, and what to call that.
    pub fast: Vec<(f64, usize)> }

/// The time over which a change may come and go, in seconds.
const PACE: f64 = 0.12;
/// How hard a contact may push before it gives way.
const FIRM: f64 = 2.0;

pub struct Found { /// The turn of each joint axis at each key, by axis.
    pub keys: Vec<Vec<f64>>, pub wants: Vec<Want>, pub rounds: usize,
    /// The labels that push back, by how hard, near each time.
    pub push: Vec<(f64, usize, f64)> }

impl Plan {
    fn dofs(&self) -> usize { self.weight.len() }
    /// The unknown of a key, or none if it is held.
    fn slot(&self, k: usize) -> Option<usize> {
        let n = self.times.len();
        if self.round { return Some(if k + 1 == n { 0 } else { k }); }
        if (k == 0 && self.ends[0]) || (k + 1 == n && self.ends[1]) { None } else { Some(k - self.ends[0] as usize) }
    }
    fn slots(&self) -> usize { (0..self.times.len()).filter_map(|k| self.slot(k)).max().map_or(0, |m| m + 1) }
    /// Each unknown key's share at a time.
    fn shares(&self, t: f64) -> Vec<(usize, f64)> {
        let mut out: Vec<(usize, f64)> = vec![];
        for (k, s) in Curve::shares(&self.times, self.round, t) {
            let Some(k) = self.slot(k) else { continue };
            match out.iter_mut().find(|o| o.0 == k) { Some(o) => o.1 += s, None => out.push((k, s)) }
        }
        out
    }
    /// How fast each goes from one key to the next, held to what it may.
    fn speeds(&self) -> Vec<Moment> {
        (1..self.times.len()).map(|k| {
            let h = self.times[k] - self.times[k - 1];
            let shares = [(k, 1.0 / h), (k - 1, -1.0 / h)].into_iter().filter_map(|(k, s)| Some((self.slot(k)?, s))).collect();
            // In hundredths of the most, so that it is kept as closely as the rest.
            let lines = self.fast.iter().enumerate().flat_map(|(j, &(most, label))| [1.0, -1.0].map(|way| Line { gain: vec![(j, 100.0 * way / most)], at: 100.0, equal: false, kind: Kind::Guard, t: 0.5 * (self.times[k] + self.times[k - 1]), label })).collect();
            Moment { shares, lines }
        }).collect()
    }
    fn keys(&self, x: &[f64]) -> Vec<Vec<f64>> { (0..self.dofs()).map(|d| (0..self.times.len()).map(|k| self.slot(k).map_or(0.0, |s| x[s * self.dofs() + d])).collect()).collect() }

    /// The cost of a change, as rows whose squares add up: its size, its speed and how that changes.
    fn cost(&self) -> Vec<Vec<(usize, f64)>> {
        let (n, d) = (self.times.len(), self.dofs());
        let long = (self.times[n - 1] - self.times[0]).max(1e-9);
        let mut rows = vec![];
        let mut push = |terms: Vec<(usize, f64)>, by: f64| {
            for j in 0..d {
                let w = (self.weight[j] * by).sqrt();
                let mut row: Vec<(usize, f64)> = vec![];
                for &(k, s) in &terms { if let Some(k) = self.slot(k) { let i = k * d + j; match row.iter_mut().find(|r| r.0 == i) { Some(r) => r.1 += s * w, None => row.push((i, s * w)) } } }
                if !row.is_empty() { rows.push(row); }
            }
        };
        for k in 0..n {
            let h = |i: usize| self.times[i + 1] - self.times[i];
            let own = 0.5 * (if k > 0 { h(k - 1) } else { 0.0 } + if k + 1 < n { h(k) } else { 0.0 }) / long;
            push(vec![(k, 1.0)], own);
            if k + 1 < n { push(vec![(k, -1.0 / h(k)), (k + 1, 1.0 / h(k))], h(k) / long * PACE.powi(2)); }
            let around = if k > 0 && k + 1 < n { Some((k - 1, k + 1, h(k - 1), h(k))) } else if self.round && k == 0 && n > 2 { Some((n - 2, 1, h(n - 2), h(0))) } else { None };
            if let Some((p, q, a, b)) = around {
                let m = 0.5 * (a + b);
                push(vec![(p, 1.0 / (a * m)), (k, -(1.0 / a + 1.0 / b) / m), (q, 1.0 / (b * m))], m / long * PACE.powi(4));
            }
        }
        rows
    }
}

/// The sum of products, four at a time.
fn along(a: &[f64], b: &[f64]) -> f64 {
    let (x, y) = (a.chunks_exact(4), b.chunks_exact(4));
    let rest: f64 = x.remainder().iter().zip(y.remainder()).map(|(a, b)| a * b).sum();
    let mut four = [0.0; 4];
    for (a, b) in x.zip(y) { for k in 0..4 { four[k] += a[k] * b[k]; } }
    rest + four.iter().sum::<f64>()
}

/// Which axes share a line, or are led to one another by those that do: a set for each.
/// Limbs that have nothing to do with each other are then no work for each other.
fn sets(d: usize, all: &[Moment]) -> Vec<Vec<usize>> {
    let mut of: Vec<usize> = (0..d).collect();
    for l in all.iter().flat_map(|m| &m.lines) { if let Some(&(a, _)) = l.gain.first() { for &(b, _) in &l.gain[1..] { let (x, y) = (of[a], of[b]); if x != y { of.iter_mut().filter(|o| **o == y).for_each(|o| *o = x); } } } }
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (j, o) in of.into_iter().enumerate() { out.entry(o).or_default().push(j); }
    out.into_values().collect()
}

/// A square, symmetric matrix, each row from its first number to the diagonal.
struct Sky { from: Vec<usize>, rows: Vec<Vec<f64>> }

impl Sky {
    fn new(n: usize, terms: &[Vec<(usize, f64)>]) -> Sky {
        let mut from: Vec<usize> = (0..n).collect();
        for t in terms { if let Some(lo) = t.iter().map(|x| x.0).min() { for (i, _) in t { from[*i] = from[*i].min(lo); } } }
        Sky { rows: (0..n).map(|i| vec![0.0; i - from[i] + 1]).collect(), from }
    }
    fn add(&mut self, t: &[(usize, f64)], by: f64) { for &(i, a) in t { for &(j, b) in t { if j <= i { let c = j - self.from[i]; self.rows[i][c] += by * a * b; } } } }
    /// Solve in place.
    fn solve(mut self, b: &mut [f64]) {
        let n = b.len();
        for i in 0..n {
            let fi = self.from[i];
            for j in fi..i {
                let fj = self.from[j];
                let lo = fi.max(fj);
                let s = along(&self.rows[i][lo - fi..j - fi], &self.rows[j][lo - fj..j - fj]);
                self.rows[i][j - fi] = (self.rows[i][j - fi] - s) / self.rows[j][j - fj];
            }
            let s = along(&self.rows[i][..i - fi], &self.rows[i][..i - fi]);
            self.rows[i][i - fi] = (self.rows[i][i - fi] - s).max(1e-14).sqrt();
        }
        for i in 0..n { let f = self.from[i]; let s: f64 = (f..i).map(|k| self.rows[i][k - f] * b[k]).sum(); b[i] = (b[i] - s) / self.rows[i][i - f]; }
        for i in (0..n).rev() { let f = self.from[i]; b[i] /= self.rows[i][i - f]; for k in f..i { b[k] -= self.rows[i][k - f] * b[i]; } }
    }
}

/// A want as a straight line in the turns at its moment: `at` + `gain` · turns.
struct Line { gain: Vec<(usize, f64)>, at: f64, equal: bool, kind: Kind, t: f64, label: usize }

/// One moment, with each key's share in it and every line about it.
struct Moment { shares: Vec<(usize, f64)>, lines: Vec<Line> }

impl Moment {
    /// The turn of each axis then.
    fn turns(&self, dofs: usize, x: &[f64]) -> Vec<f64> { (0..dofs).map(|j| self.shares.iter().map(|&(k, s)| s * x[k * dofs + j]).sum()).collect() }
}

/// Every want as a line about the change `x`, moment by moment.
fn moments(plan: &Plan, wants: &[Want], x: &[f64]) -> Vec<Moment> {
    let mut out: BTreeMap<u64, Moment> = BTreeMap::new();
    for w in wants {
        let m = out.entry(w.t.to_bits()).or_insert_with(|| Moment { shares: plan.shares(w.t), lines: vec![] });
        let turns = m.turns(plan.dofs(), x);
        let gain: Vec<(usize, f64)> = w.gain.iter().copied().filter(|g| g.1 != 0.0).collect();
        let at = w.have - gain.iter().map(|&(j, g)| g * turns[j]).sum::<f64>();
        m.lines.push(Line { gain, at, equal: w.equal, kind: w.kind, t: w.t, label: w.label });
    }
    out.into_values().collect()
}

/// The lines of this round, the last, and the bones, each moment's together.
fn join(fresh: &[Moment], old: &[Moment], own: Vec<Moment>) -> Vec<Moment> {
    let copy = |m: &Moment| Moment { shares: m.shares.clone(), lines: m.lines.iter().map(|l| Line { gain: l.gain.clone(), ..*l }).collect() };
    fresh.iter().chain(old).filter(|m| !m.lines.is_empty()).map(copy).chain(own).collect()
}

/// The push of a line that is at `v`, and whether it still grows from there.
fn force(l: &Line, p: f64, firm: f64, v: f64) -> (f64, bool) {
    let f = p - firm * v;
    if l.equal { (f, true) } else if f <= 0.0 { (0.0, false) } else if l.kind == Kind::Contact && f >= FIRM { (FIRM, false) } else { (f, true) }
}

/// The least cost that keeps every line, contacts as far as they can be, and how hard each pushes.
fn least(d: usize, n: usize, cost: &[Vec<(usize, f64)>], all: &[Moment], x: &[f64], near: (f64, &[f64])) -> (Vec<f64>, Vec<Vec<f64>>) {
    let sum = |t: &[(usize, f64)], x: &[f64]| t.iter().map(|&(i, g)| g * x[i]).sum::<f64>();
    // The matrix has one set of axes after the other, each key by key.
    let sets = sets(d, all);
    let mut place = vec![0; n];
    let mut next = 0;
    for set in &sets { for k in 0..n / d.max(1) { for &j in set { place[k * d + j] = next; next += 1; } } }
    let placed = |t: &[(usize, f64)]| -> Vec<(usize, f64)> { t.iter().map(|&(i, g)| (place[i], g)).collect() };
    // Every key a moment has a share in goes with every other.
    let blocks = all.iter().flat_map(|m| { let place = &place; sets.iter().map(move |set| m.shares.iter().flat_map(|&(k, _)| set.iter().map(move |j| (place[k * d + j], 0.0))).collect::<Vec<(usize, f64)>>()) });
    let own: Vec<Vec<(usize, f64)>> = cost.iter().map(|c| placed(c)).collect();
    let mut still = Sky::new(n, &own.iter().cloned().chain(blocks).collect::<Vec<_>>());
    for c in &own { still.add(c, 1.0); }
    for i in 0..n { let c = i - still.from[i]; still.rows[i][c] += 1e-9 + near.0; }
    let (mut x, mut push) = (x.to_vec(), all.iter().map(|m| vec![0.0; m.lines.len()]).collect::<Vec<_>>());
    // Soft at first, so that lines which are far off agree on which way to go, then as firm as what is close enough.
    let far = all.iter().flat_map(|m| { let u = m.turns(d, &x); m.lines.iter().map(move |l| { let v = l.at + sum(&l.gain, &u); if l.equal { v.abs() } else { -v } }) }).fold(1.0, f64::max);
    let mut firm = (FIRM / far).min(1.0);
    let (mut best, mut stuck) = (f64::INFINITY, 0);
    for _ in 0..60 {
        for _ in 0..20 {
            let mut m = Sky { from: still.from.clone(), rows: still.rows.clone() };
            let mut b = vec![0.0; n];
            for (i, c) in near.1.iter().enumerate() { b[place[i]] = near.0 * c; }
            for (at, push) in all.iter().zip(&push) {
                let turns = at.turns(d, &x);
                let (mut h, mut g) = (vec![0.0; d * d], vec![0.0; d]);
                for (l, p) in at.lines.iter().zip(push) {
                    let (f, grows) = force(l, *p, firm, l.at + sum(&l.gain, &turns));
                    if !grows && f == 0.0 { continue; }
                    let f = if grows { p - firm * l.at } else { f };
                    for &(i, a) in &l.gain { g[i] += a * f; if grows { for &(j, b) in &l.gain { h[i * d + j] += firm * a * b; } } }
                }
                for set in &sets { for (at_i, &i) in set.iter().enumerate() {
                    let across: Vec<f64> = set.iter().map(|&j| h[i * d + j]).collect();
                    for &(k, s) in &at.shares {
                        let row = place[k * d + i];
                        b[row] += s * g[i];
                        // The axes of a set are side by side at each key.
                        for &(q, r) in &at.shares {
                            if q > k { continue; }
                            let many = if q == k { at_i + 1 } else { set.len() };
                            let c = place[q * d + set[0]] - m.from[row];
                            for (x, h) in m.rows[row][c..c + many].iter_mut().zip(&across) { *x += s * r * h; }
                        }
                    }
                } }
            }
            m.solve(&mut b);
            let step: Vec<f64> = place.iter().zip(&x).map(|(p, x)| b[*p] - x).collect();
            let long = step.iter().fold(0.0f64, |m, s| m.max(s.abs()));
            if long < 1e-7 { break; }
            // The whole is a bowl, so along the step there is one lowest place.
            let own: Vec<(f64, f64)> = cost.iter().map(|c| (sum(c, &x), sum(c, &step))).collect();
            let of: Vec<(&Line, f64, f64, f64)> = all.iter().zip(&push).flat_map(|(m, p)| { let (u, v) = (m.turns(d, &x), m.turns(d, &step)); m.lines.iter().zip(p).map(move |(l, p)| (l, *p, l.at + sum(&l.gain, &u), sum(&l.gain, &v))) }).collect();
            let slope = |s: f64| own.iter().map(|(a, d)| (a + s * d) * d).sum::<f64>() + step.iter().zip(&x).zip(near.1).map(|((d, x), c)| near.0 * (x + s * d - c) * d).sum::<f64>() - of.iter().map(|(l, p, v, d)| force(l, *p, firm, v + s * d).0 * d).sum::<f64>();
            let (mut lo, mut hi) = (0.0, 1.0);
            if slope(1.0) > 0.0 { for _ in 0..40 { let mid = 0.5 * (lo + hi); if slope(mid) > 0.0 { hi = mid } else { lo = mid } } } else { lo = 1.0; }
            for (x, s) in x.iter_mut().zip(&step) { *x += lo * s; }
            if lo * long < 1e-7 { break; }
        }
        let mut off: f64 = 0.0;
        for (m, push) in all.iter().zip(&mut push) {
            let turns = m.turns(d, &x);
            for (l, p) in m.lines.iter().zip(push) {
                let next = force(l, *p, firm, l.at + sum(&l.gain, &turns)).0;
                off = off.max((next - *p).abs() / firm);
                *p = next;
            }
        }
        if firm >= 1.0 {
            // Some can't be kept together, and pushing longer changes nothing.
            if off < 0.98 * best { best = off; stuck = 0; } else { stuck += 1; }
            if off < 0.05 || stuck >= 6 { break; }
        }
        firm = (3.0 * firm).min(1.0);
    }
    (x, push)
}

/// Whether a set of wants is kept closely enough.
pub fn kept(wants: &[Want], kind: Kind) -> bool { wants.iter().all(|w| w.kind != kind || w.short() <= 1.0) }

/// What to ask of some keys: what the bones alone say, or what the skin says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask { Bones, Skin }

/// Find the keys. `look` measures the wants for some keys.
pub fn refine(plan: &Plan, rounds: usize, look: &mut dyn FnMut(&[Vec<f64>], Ask) -> anyhow::Result<Vec<Want>>) -> anyhow::Result<Found> {
    let (d, n) = (plan.dofs(), plan.slots() * plan.dofs());
    let cost = plan.cost();
    // What it is about: least change once all is kept, and until then what is short, guards first.
    let price = |x: &[f64], bones: &[Want], skin: &[Want]| -> f64 {
        let own: f64 = cost.iter().map(|c| c.iter().map(|&(i, g)| g * x[i]).sum::<f64>().powi(2)).sum();
        own * 0.5 + bones.iter().chain(skin).map(|w| if w.kind == Kind::Guard { 20.0 * FIRM * (w.short() - 0.5).max(0.0) } else { FIRM * w.short() }).sum::<f64>()
    };
    let good = |b: &[Want], s: &[Want], k: Kind| kept(b, k) && kept(s, k);
    let mut x = vec![0.0; n];
    let (mut bones, mut skin) = (look(&plan.keys(&x), Ask::Bones)?, look(&plan.keys(&x), Ask::Skin)?);
    let mut now = price(&x, &bones, &skin);
    let mut push = vec![];
    // What was found in the last round still counts, so a place that was just cleared isn't let back in.
    let mut old: Vec<Moment> = vec![];
    let mut used = 0;
    let mut best: Option<(Vec<f64>, Vec<Want>, Vec<Want>, f64)> = None;
    // The furthest any key goes in one round, in radians, while a straight line still tells the truth.
    let mut reach = 0.35;
    while used < rounds && n > 0 && !(used == 0 && good(&bones, &skin, Kind::Contact) && good(&bones, &skin, Kind::Guard)) {
        used += 1;
        let fresh = moments(plan, &skin, &x);
        let mut took = false;
        let before = now;
        for _ in 0..5 {
            // Settle the bones for these lines of the skin.
            let mut next = x.clone();
            let mut hold = 0.0;
            for _ in 0..8 {
                let own = moments(plan, &look(&plan.keys(&next), Ask::Bones)?, &next);
                let mut lines: Vec<Moment> = join(&fresh, &old, own);
                lines.extend(plan.speeds());
                let (mut to, mut pushes) = least(d, n, &cost, &lines, &next, (hold, &x));
                // Held back just enough to stay within reach.
                while to.iter().zip(&x).any(|(a, b)| (a - b).abs() > reach) && hold < 1e12 {
                    hold = (8.0 * hold).max(1.0);
                    (to, pushes) = least(d, n, &cost, &lines, &next, (hold, &x));
                }
                let went = to.iter().zip(&next).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                next = to;
                push = lines.iter().zip(&pushes).flat_map(|(m, p)| m.lines.iter().zip(p)).filter(|(_, p)| p.abs() > 0.05).map(|(l, p)| (l.t, l.label, p.abs())).collect();
                if went < 1e-4 { break; }
            }
            let (b, s) = (look(&plan.keys(&next), Ask::Bones)?, look(&plan.keys(&next), Ask::Skin)?);
            let price = price(&next, &b, &s);
            let went = next.iter().zip(&x).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            if price < before - 1e-6 * before.abs().max(1e-6) { (x, bones, skin, now, took) = (next, b, s, price, true); reach = (2.0 * reach).min(0.35); break; }
            reach = 0.35 * went.min(reach);
            if went < 1e-4 { break; }
        }
        let done = good(&bones, &skin, Kind::Contact) && good(&bones, &skin, Kind::Guard);
        if took && good(&bones, &skin, Kind::Guard) && best.as_ref().is_none_or(|b| now < b.3) { best = Some((x.clone(), bones.clone(), skin.clone(), now)); }
        old = fresh;
        for m in &mut old { m.lines.retain(|l| l.kind == Kind::Contact); }
        if !took || before - now < if done { 1e-3 * before.max(0.1) } else { 1e-2 * before } { break; }
    }
    // Something that must be kept isn't: the last change that kept it, or none.
    if !good(&bones, &skin, Kind::Guard) {
        match best { Some((a, b, s, _)) => { x = a; bones = b; skin = s; } None => { x = vec![0.0; n]; bones = look(&plan.keys(&x), Ask::Bones)?; skin = look(&plan.keys(&x), Ask::Skin)?; } }
    }
    let mut wants = bones;
    wants.append(&mut skin);
    let mut by: HashMap<(u64, usize), f64> = HashMap::new();
    for (t, l, p) in push { *by.entry((t.to_bits(), l)).or_default() += p; }
    let mut push: Vec<(f64, usize, f64)> = by.into_iter().map(|((t, l), p)| (f64::from_bits(t), l, p)).collect();
    push.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.2.total_cmp(&a.2)).then(a.1.cmp(&b.1)));
    Ok(Found { keys: plan.keys(&x), wants, rounds: used, push })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(round: bool, dofs: usize) -> Plan { Plan { times: (0..=20).map(|k| k as f64 * 0.05).collect(), round, ends: [!round; 2], weight: vec![1.0; dofs], fast: vec![(50.0, 9); dofs] } }
    fn at(p: &Plan, keys: &[f64], t: f64) -> f64 { Curve::shares(&p.times, p.round, t).into_iter().map(|(k, s)| keys[k] * s).sum() }

    #[test]
    fn it_gives_just_what_is_asked_smoothly_and_rests_where_it_is_held() {
        let p = plan(false, 1);
        let looks: Vec<f64> = (0..=60).map(|i| i as f64 / 60.0).collect();
        // A bump that must be cleared, in units of a thousandth of a radian.
        let need = |t: f64| 0.2 * (-((t - 0.5) / 0.08).powi(2)).exp();
        let f = refine(&p, 12, &mut |k, a| Ok(if a == Ask::Bones { vec![] } else { looks.iter().map(|&t| Want { t, kind: Kind::Contact, equal: false, have: 1000.0 * (at(&p, &k[0], t) - need(t)), gain: vec![(0, 1000.0)], label: 0 }).collect() })).unwrap();
        assert!(kept(&f.wants, Kind::Contact));
        assert!(f.keys[0][0] == 0.0 && f.keys[0][20] == 0.0);
        let top = f.keys[0].iter().cloned().fold(0.0, f64::max);
        assert!((0.195..0.23).contains(&top), "{top}");
        // It comes and goes no faster than it must.
        let fastest = (0..200).map(|i| (at(&p, &f.keys[0], (i + 1) as f64 / 200.0) - at(&p, &f.keys[0], i as f64 / 200.0)).abs() * 200.0).fold(0.0, f64::max);
        assert!(fastest < 2.5, "{fastest}");
    }

    #[test]
    fn a_contact_gives_way_to_a_guard_and_says_what_held_it() {
        let p = plan(true, 2);
        // The first axis may turn only a little, and the second does nothing for the contact.
        let f = refine(&p, 12, &mut |k, a| Ok((0..40).flat_map(|i| { let t = i as f64 / 40.0; let v = at(&p, &k[0], t); [
            Want { t, kind: Kind::Contact, equal: false, have: 1000.0 * (v - 0.3), gain: vec![(0, 1000.0)], label: 0 },
            Want { t, kind: Kind::Guard, equal: false, have: 500.0 * (0.1 - v), gain: vec![(0, -500.0)], label: 7 }] }).filter(|w: &Want| (w.kind == Kind::Guard) == (a == Ask::Bones)).collect())).unwrap();
        assert!(kept(&f.wants, Kind::Guard) && !kept(&f.wants, Kind::Contact));
        assert!(f.keys[0].iter().all(|x| (0.095..0.1021).contains(x)), "{:?}", f.keys[0]);
        assert!(f.keys[1].iter().all(|x| x.abs() < 1e-6) && f.push.iter().any(|p| p.1 == 7));
        assert_eq!(f.keys[0][0], f.keys[0][20]);
    }

    #[test]
    fn two_axes_share_the_work_and_keep_a_place_still() {
        let p = plan(true, 3);
        // Clear by a + b, while a - c stays where it is.
        let f = refine(&p, 20, &mut |k, a| Ok((0..40).flat_map(|i| { let t = i as f64 / 40.0; let v: Vec<f64> = (0..3).map(|d| at(&p, &k[d], t)).collect(); [
            Want { t, kind: Kind::Contact, equal: false, have: 1000.0 * (v[0].sin() + v[1] - 0.2), gain: vec![(0, 1000.0 * v[0].cos()), (1, 1000.0)], label: 0 },
            Want { t, kind: Kind::Guard, equal: true, have: 1000.0 * (v[0] - v[2]), gain: vec![(0, 1000.0), (2, -1000.0)], label: 1 }] }).filter(|w: &Want| (w.kind == Kind::Guard) == (a == Ask::Bones)).collect())).unwrap();
        assert!(kept(&f.wants, Kind::Guard) && kept(&f.wants, Kind::Contact));
        // The one that drags another along with it does half as much.
        let (a, b, c) = (f.keys[0][5], f.keys[1][5], f.keys[2][5]);
        assert!((a - c).abs() < 1.1e-3 && (b / a - 2.0).abs() < 0.05, "{a} {b} {c}");
    }

    #[test]
    fn it_goes_no_faster_than_it_may() {
        let p = Plan { fast: vec![(1.0, 5)], ..plan(false, 1) };
        // More than there is time for at the edges of the middle second.
        let f = refine(&p, 12, &mut |k, a| Ok(if a == Ask::Bones { vec![] } else { (12..=28).map(|i| { let t = i as f64 / 40.0; Want { t, kind: Kind::Contact, equal: false, have: 1000.0 * (at(&p, &k[0], t) - 0.45), gain: vec![(0, 1000.0)], label: 0 } }).collect() })).unwrap();
        assert!(!kept(&f.wants, Kind::Contact) && f.push.iter().any(|p| p.1 == 5));
        assert!(f.keys[0].windows(2).all(|w| (w[1] - w[0]).abs() < 0.05 * 1.02), "{:?}", f.keys[0]);
        assert!(f.keys[0][10] > 0.44);
    }

    #[test]
    fn nothing_is_changed_where_nothing_is_wrong() {
        let p = plan(false, 1);
        let f = refine(&p, 12, &mut |_, _| Ok(vec![Want { t: 0.5, kind: Kind::Contact, equal: false, have: 3.0, gain: vec![(0, 1.0)], label: 0 }])).unwrap();
        assert!(f.rounds == 0 && f.keys[0].iter().all(|x| *x == 0.0));
    }
}
