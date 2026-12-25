//! What pushes back on parts that swing: simple solid shapes for the solver, made from the skin that each bone leads,
//! and the skin itself measured afterwards, so that the shapes never have to vouch for themselves.
use super::*;
use gb_physics::{Hit, On, Solid, Touch};
use std::collections::BTreeSet;

/// How many ways to look for a shape's corners. The shape is then about 1% of its radius inside the skin's own hull.
const WAYS: usize = 96;
/// Two shapes that lie this share of the thinner one's thickness in each other at rest can't tell which way is out.
const DEEP: f64 = 0.5;

/// At how many moments of a push to measure how far apart the skin is.
const GAPS: usize = 16;

/// One shape: the skin that a bone leads of one part.
struct Shape { solid: Solid, bone: usize, part: usize, piece: Option<usize>, sides: Vec<usize>, rest: Vec<V3>, thick: f64, skin: BTreeSet<u32> }

pub struct Hits {
    level: Level,
    sides: Vec<Side>,
    pub ground: bool,
    shapes: Vec<Shape>,
    pairs: Vec<(usize, usize, f64)>,
    /// The bones whose way the solver has to know.
    pub movers: Vec<usize>,
    /// The piece that moves each bone, and the first piece of each part that swings on its own.
    piece: Vec<Option<usize>>,
    tops: Vec<(usize, Vec<usize>)>,
    joined: BTreeSet<String>,
    buried: BTreeSet<String>,
}

/// What of the creature it is made from: the pieces that swing, and how their bones stand on them as the clip begins.
pub struct On_<'a> { pub asset: &'a Asset, pub recipe: &'a Recipe, pub source: &'a Recipe, pub heavy: &'a [usize], pub links: &'a [Link], pub start: (&'a [Quat], &'a [V3]), pub s: f64 }

fn shown(x: &On_, clips: Vec<Clip>) -> Result<Shown> { Shown::clay(x.asset.clone(), clips, x.recipe, rows(x.source)) }

/// Ways that point evenly all round.
fn ways() -> Vec<V3> { (0..WAYS).map(|i| { let y = 1.0 - 2.0 * (i as f64 + 0.5) / WAYS as f64; let (r, a) = ((1.0 - y * y).sqrt(), i as f64 * std::f64::consts::PI * (3.0 - 5f64.sqrt())); [r * a.cos(), y, r * a.sin()] }).collect() }

impl Hits {
    pub fn new(names: &[String], x: &On_) -> Result<Hits> {
        let (asset, s) = (x.asset, x.s);
        let level = shown(x, vec![])?.level(0)?;
        let ground = names.iter().any(|n| n == "ground");
        let mut sides_: Vec<Side> = vec![];
        for n in names.iter().filter(|n| *n != "ground") { for q in sides(&level, n).with_context(|| format!("--hits: {n}. Write ground for the ground"))? { if !sides_.iter().any(|o| o.same(&q)) { sides_.push(q); } } }
        let up = |b: usize| std::iter::successors(Some(b), |&b| asset.bones[b].parent);
        let piece: Vec<Option<usize>> = (0..asset.bones.len()).map(|b| up(b).find_map(|u| x.heavy.iter().position(|h| *h == u))).collect();
        let part: HashMap<u32, usize> = level.groups.iter().enumerate().flat_map(|(i, g)| g.1.iter().map(move |p| (*p, i))).collect();
        // The skin of each shape: all that swings, and what was named of the rest.
        let mut skin: BTreeMap<(usize, usize), (BTreeSet<u32>, BTreeSet<usize>)> = BTreeMap::new();
        for f in 0..level.part.len() {
            let b = level.led[f] as usize;
            let on: Vec<usize> = (0..sides_.len()).filter(|k| sides_[*k].has(&level, f)).collect();
            if piece[b].is_none() && on.is_empty() { continue; }
            let one = skin.entry((b, part[&level.part[f]])).or_default();
            one.0.extend(&level.mesh.indices[3 * f..3 * f + 3]);
            one.1.extend(on);
        }
        let (ways, (sq, sp)) = (ways(), x.start);
        let at = |v: u32| [0, 1, 2].map(|k| level.mesh.rest[3 * v as usize + k] as f64);
        // A scrap of skin that lies flat is no solid.
        let shape = |bone: usize, part: usize, skin: BTreeSet<u32>, on: BTreeSet<usize>| -> Option<Shape> {
            let all: Vec<V3> = skin.iter().copied().map(at).collect();
            if all.len() < 4 { return None; }
            let ends: Vec<(usize, f64)> = ways.iter().map(|w| all.iter().enumerate().map(|(i, p)| (i, dot(*p, *w))).fold((0, f64::NEG_INFINITY), |a, b| if b.1 > a.1 { b } else { a })).collect();
            let thick = ways.iter().zip(&ends).map(|(w, e)| e.1 - all.iter().map(|p| dot(*p, *w)).fold(f64::INFINITY, f64::min)).fold(f64::INFINITY, f64::min);
            let mut corners: Vec<usize> = ends.iter().map(|e| e.0).collect();
            corners.sort_unstable();
            corners.dedup();
            let rest: Vec<V3> = corners.iter().map(|i| all[*i]).collect();
            let own = scale(asset.bones[bone].rest, s);
            let solid = match piece[bone] {
                None => Solid { on: On::Mover(0), corners: rest.iter().map(|p| sub(*p, own)).collect() },
                Some(i) => {
                    let h = x.heavy[i];
                    let (q, p) = (quat_mul(quat_conj(sq[h]), sq[bone]), scale(quat_rotate(quat_conj(sq[h]), sub(sp[bone], sp[h])), s));
                    Solid { on: On::Piece(i), corners: rest.iter().map(|c| add(p, quat_rotate(q, sub(*c, own)))).collect() }
                }
            };
            (thick > 1e-4 * level.mesh.height() && gb_physics::shell(&solid.corners).is_some()).then(|| Shape { solid, bone, part, piece: piece[bone], sides: on.into_iter().collect(), rest, thick, skin })
        };
        let mut shapes: Vec<Shape> = skin.into_iter().filter_map(|((bone, part), (skin, on))| shape(bone, part, skin, on)).collect();
        // What hangs on the body is joined to it, and skin folds there. Only what is further from the join than it is thick can hit.
        let mut free: Vec<Option<usize>> = vec![None; shapes.len()];
        for (t, h) in x.heavy.iter().enumerate().filter(|(i, _)| x.links[*i].on.is_none()) {
            let own = |f: &usize| piece[level.led[*f] as usize] == Some(t);
            let corners = |f: usize| level.mesh.indices[3 * f..3 * f + 3].iter().copied();
            let mine: BTreeSet<u32> = (0..level.part.len()).filter(own).flat_map(corners).collect();
            let seam: Vec<V3> = (0..level.part.len()).filter(|f| piece[level.led[*f] as usize].is_none()).flat_map(corners).filter(|v| mine.contains(v)).collect::<BTreeSet<_>>().into_iter().map(at).chain([scale(asset.bones[*h].rest, s)]).collect();
            for k in 0..free.len() {
                if shapes[k].piece != Some(t) { continue; }
                let far: BTreeSet<u32> = shapes[k].skin.iter().copied().filter(|v| { let p = at(*v); seam.iter().all(|q| len(sub(p, *q)) > 0.5 * shapes[k].thick) }).collect();
                if let Some(one) = shape(shapes[k].bone, shapes[k].part, far, BTreeSet::new()) { free[k] = Some(shapes.len()); shapes.push(one); }
            }
        }
        let (mut pairs, mut joined, mut buried) = (vec![], BTreeSet::new(), BTreeSet::new());
        let call = |x: &Shape| if asset.bones[x.bone].name == level.groups[x.part].0 { asset.bones[x.bone].name.clone() } else { format!("{} on {}", level.groups[x.part].0, asset.bones[x.bone].name) };
        for a in 0..free.len() {
            for b in a + 1..free.len() {
                let (mut a, mut b) = (a, b);
                let (p, q) = (&shapes[a], &shapes[b]);
                if p.piece == q.piece || !(p.piece.is_some() && !q.sides.is_empty() || q.piece.is_some() && !p.sides.is_empty()) { continue; }
                // Where one hangs on the other they are always in contact.
                let hangs = |p: &Shape, q: &Shape| p.piece.is_some_and(|i| match (x.links[i].on, q.piece) { (Some(o), Some(j)) => o == j, (None, None) => asset.bones[x.heavy[i]].parent == Some(q.bone), _ => false });
                let two = || format!("{} and {}", call(p), call(q));
                if hangs(p, q) || hangs(q, p) || p.skin.intersection(&q.skin).next().is_some() {
                    match (p.piece, q.piece) {
                        (Some(_), None) if free[a].is_some() => a = free[a].unwrap(),
                        (None, Some(_)) if free[b].is_some() => b = free[b].unwrap(),
                        _ => { joined.insert(two()); continue; }
                    }
                }
                let two = || format!("{} and {}", call(p), call(q));
                let (p, q) = (&shapes[a], &shapes[b]);
                let still = |x: &Shape| Solid { on: x.solid.on, corners: x.rest.clone() };
                let deep = gb_physics::depth((&still(p), QID, [0.0; 3]), (&still(q), QID, [0.0; 3]), 0.0).unwrap_or(0.0).max(0.0);
                if deep > DEEP * p.thick.min(q.thick) { buried.insert(two()); continue; }
                pairs.push((a, b, deep));
            }
        }
        ensure!(ground || !pairs.is_empty(), "--hits: nothing that swings can hit {}, as {}. Name another part, or what is further down the one that swings", names.join(", "),
            if !joined.is_empty() { "they are joined there" } else if !buried.is_empty() { "they lie in each other at rest" } else { "it is all one piece" });
        // Only what can be hit has to be there.
        let used: Vec<usize> = (0..shapes.len()).filter(|k| shapes[*k].piece.is_some() || pairs.iter().any(|p| p.0 == *k || p.1 == *k)).collect();
        for p in &mut pairs { p.0 = used.binary_search(&p.0).unwrap(); p.1 = used.binary_search(&p.1).unwrap(); }
        let mut k = 0;
        shapes.retain(|_| { k += 1; used.binary_search(&(k - 1)).is_ok() });
        let mut movers: Vec<usize> = shapes.iter().filter(|x| x.piece.is_none()).map(|x| x.bone).collect();
        movers.dedup();
        for x in &mut shapes { if x.piece.is_none() { x.solid.on = On::Mover(movers.iter().position(|m| *m == x.bone).unwrap()); } }
        let top = |i: usize| std::iter::successors(Some(i), |i| x.links[*i].on).last().unwrap();
        let tops = (0..x.links.len()).filter(|i| x.links[*i].on.is_none()).map(|t| (t, (0..x.links.len()).filter(|i| top(*i) == t).collect())).collect();
        Ok(Hits { level, sides: sides_, ground, shapes, pairs, movers, piece, tops, joined, buried })
    }

    pub fn touch(&self, movers: Vec<Vec<(Quat, V3)>>, ground: Vec<bool>, gap: f64, friction: f64) -> Touch {
        Touch { movers, solids: self.shapes.iter().map(|x| x.solid.clone()).collect(), pairs: self.pairs.clone(), ground, gap, friction }
    }

    /// What pushed, how hard and when, and then what the skin of the saved clip does there, beside what it did before.
    pub fn report(&self, x: &On_, seen: &After, hits: &[Hit], gap: f64, friction: f64, out: Option<&Path>) -> Result<(Value, Option<String>)> {
        let (l, times, bone) = (&self.level, seen.times, |i: usize| x.asset.bones[x.heavy[i]].name.as_str());
        let enough = 1e-3 * l.mesh.height();
        // Several shapes of one bone, or on one bone, are one push.
        let mut by: BTreeMap<(usize, Option<(usize, usize)>), Vec<f64>> = BTreeMap::new();
        for h in hits {
            let (a, b) = (&self.shapes[h.a], h.b.map(|b| &self.shapes[b]));
            let (own, other) = if a.piece.is_some() && b.is_none_or(|b| b.piece.is_none() || !b.sides.is_empty()) { (a, b) } else { (b.unwrap(), Some(a)) };
            let sum = by.entry((own.piece.unwrap(), other.map(|o| (o.part, o.bone)))).or_insert_with(|| vec![0.0; h.force.len()]);
            for (s, f) in sum.iter_mut().zip(&h.force) { *s += f; }
        }
        let mut pushed: Vec<(f64, usize, usize, Option<(usize, usize)>, Value)> = by.iter().filter_map(|((i, on), force)| {
            let (most, f) = force.iter().enumerate().fold((0.0, 0), |m, (f, x)| if *x > m.0 { (*x, f) } else { m });
            if most <= 0.0 { return None; }
            let mut spans: Vec<[f64; 2]> = vec![];
            for f in (0..force.len()).filter(|f| force[*f] > 0.0) { match spans.last_mut() { Some(s) if s[1] == times[f] => s[1] = times[f + 1], _ => spans.push([times[f], times[f + 1]]) } }
            let mut row = json!({"bone": bone(*i), "on": on.map_or("ground", |o| l.groups[o.0].0.as_str()), "mostN": round_sig(most, 3), "time": round_dp(0.5 * (times[f] + times[f + 1]), 4), "spans": spans.iter().take(12).map(|s| s.map(|t| round_dp(t, 4))).collect::<Vec<_>>()});
            if let Some(o) = on { row["onBone"] = json!(x.asset.bones[o.1].name); }
            Some((most, f, *i, *on, row))
        }).collect();
        pushed.sort_by(|a, b| b.0.total_cmp(&a.0));

        let after = seen.clip.name.clone();
        let mut was = seen.before.clone();
        was.name = format!("{after} before");
        let was_name = was.name.clone();
        let shown = shown(x, vec![was, seen.clip.clone()])?;
        let looks: Vec<f64> = (0..2 * times.len() - 1).map(|k| if k % 2 == 0 { times[k / 2] } else { 0.5 * (times[k / 2] + times[k / 2 + 1]) }).collect();
        let (mut skin, mut next, mut deepest): (Vec<Value>, Vec<String>, f64) = (vec![], vec![], 0.0);
        let mut two: Vec<(usize, usize, Pair)> = vec![];
        for (t, (_, own)) in self.tops.iter().enumerate() {
            let swings = |f: usize| self.piece[l.led[f] as usize].is_some_and(|i| own.contains(&i));
            let a = Arc::new(Patch::new(&l.mesh, &swings));
            if a.is_empty() { continue; }
            for (k, side) in self.sides.iter().enumerate() {
                let b = Arc::new(Patch::new(&l.mesh, &|f| side.has(l, f) && !swings(f)));
                if b.is_empty() || two.iter().any(|(u, j, _)| *j == k && *u == t) { continue; }
                two.push((t, k, Pair::new(&l.mesh, a.clone(), Some(b), None, &|f, g| { let (p, q) = (l.part[f as usize], l.part[g as usize]); p == q || l.onto.contains(&(p, q)) })));
            }
        }
        // Whether the shapes pushed on each other there then.
        let on = |t: usize, k: Option<usize>, at: f64| pushed.iter().any(|(_, _, i, o, _)| self.tops[t].1.contains(i) && match (k, o) { (None, None) => true, (Some(k), Some(o)) => self.shapes.iter().any(|x| (x.part, x.bone) == *o && x.sides.contains(&k)), _ => false }
            && by[&(*i, *o)].iter().enumerate().any(|(f, x)| *x > 0.0 && at >= times[f] - 1e-9 && at <= times[f + 1] + 1e-9));
        let read: Vec<Vec<[Reading; 2]>> = looks.par_iter().map(|t| {
            let (now, was) = (shown.pose(0, Some((&after, *t)))?, shown.pose(0, Some((&was_name, *t)))?);
            Ok(two.iter().map(|(_, _, p)| [p.measure_touch(&l.mesh, &now, enough), p.measure_touch(&l.mesh, &was, enough)]).collect())
        }).collect::<Result<_>>()?;
        for (n, (t, k, pair)) in two.iter().enumerate() {
            let most = |w: usize| looks.iter().zip(&read).map(|(t, r)| (r[n][w].depth, *t)).fold((0.0, 0.0), |m, x| if x.0 > m.0 { x } else { m });
            let (now, was) = (most(0), most(1));
            let names = (bone(self.tops[*t].0), self.sides[*k].name.as_str());
            let mut row = json!({"between": [names.0, names.1], "deepestM": r(now.0), "wasDeepestM": r(was.0)});
            if now.0 > 0.0 { row["time"] = json!(r(now.1)); }
            let apart = |r: &Reading| if r.depth > 0.0 { Some(0.0) } else { r.gap };
            // How far off the skin is while the shapes say that they push. That takes long to measure, so not at every look.
            let then: Vec<f64> = looks.iter().copied().filter(|at| on(*t, Some(*k), *at)).collect();
            let gaps: Vec<Option<f64>> = then.par_iter().step_by(then.len().div_ceil(GAPS).max(1)).map(|t| Ok(apart(&pair.measure(&l.mesh, &shown.pose(0, Some((&after, *t)))?, enough)))).collect::<Result<_>>()?;
            if let Some(g) = gaps.into_iter().flatten().max_by(f64::total_cmp) { row["apartWhilePushedM"] = json!(r(g)); }
            if now.0 > enough + (-gap).max(0.0) {
                if now.0 > was.0.max(deepest) && pushed.iter().any(|p| p.3.is_some()) { deepest = now.0; }
                next.push(format!("The skin of {} still goes {} m into {} at {} s.", names.0, round_sig(now.0, 2), names.1, round_dp(now.1, 3)));
            }
            skin.push(row);
        }
        if self.ground {
            let led: Vec<(usize, Vec<usize>)> = self.tops.iter().enumerate().map(|(t, (_, own))| { let mut v: Vec<usize> = (0..l.part.len()).filter(|f| self.piece[l.led[*f] as usize].is_some_and(|i| own.contains(&i))).flat_map(|f| (0..3).map(move |k| 3 * f + k)).map(|i| l.mesh.indices[i] as usize).collect(); v.sort_unstable(); v.dedup(); (t, v) }).filter(|x| !x.1.is_empty()).collect();
            let there: Vec<f64> = looks.iter().copied().filter(|t| (seen.grounded)(*t)).collect();
            let low: Vec<Vec<[f64; 2]>> = there.par_iter().map(|t| {
                let p = [shown.pose(0, Some((&after, *t)))?, shown.pose(0, Some((&was_name, *t)))?];
                Ok(led.iter().map(|(_, v)| [0, 1].map(|w| v.iter().map(|v| p[w].p[3 * v + 1] as f64).fold(f64::INFINITY, f64::min))).collect())
            }).collect::<Result<_>>()?;
            for (n, (t, _)) in led.iter().enumerate() {
                let least = |w: usize| there.iter().zip(&low).map(|(t, l)| (l[n][w], *t)).fold((f64::INFINITY, 0.0), |m, x| if x.0 < m.0 { x } else { m });
                let (now, was) = (least(0), least(1));
                let mut row = json!({"between": [bone(self.tops[*t].0), "ground"], "deepestM": r((-now.0).max(0.0)), "wasDeepestM": r((-was.0).max(0.0))});
                if now.0 > 0.0 { row["nearestM"] = json!(r(now.0)); } else { row["time"] = json!(r(now.1)); }
                if let Some(g) = there.iter().zip(&low).filter(|(at, _)| on(*t, None, **at)).map(|(_, l)| l[n][0].max(0.0)).max_by(f64::total_cmp) { row["apartWhilePushedM"] = json!(r(g)); }
                if -now.0 > enough + (-gap).max(0.0) {
                    deepest = deepest.max(-now.0);
                    next.push(format!("The skin of {} still goes {} m into the ground at {} s.", bone(self.tops[*t].0), round_sig(-now.0, 2), round_dp(now.1, 3)));
                }
                skin.push(row);
            }
        }
        if !next.is_empty() { next.push(if deepest > 0.0 { format!("The shapes are simpler than the skin. Run it again with --gap {}, or clear the rest with motion clear and an --id of its own.", round_sig(1.2 * deepest + gap, 2)) } else { "It is beside where they join, or where the shapes can't push. Clear it with motion clear and an --id of its own.".into() }); }
        let count = |pieces: bool| self.shapes.iter().filter(|x| x.piece.is_some() == pieces).count();
        let mut report = json!({"friction": friction, "gapM": r(gap), "shapes": {"swing": count(true), "stand": count(false)}, "pushes": pushed.iter().take(12).map(|p| p.4.clone()).collect::<Vec<_>>(), "skin": skin});
        if pushed.len() > 12 { report["morePushes"] = json!(pushed.len() - 12); }
        if pushed.is_empty() { report["pushes"] = json!([]); report["met"] = json!(false); }
        if !self.joined.is_empty() { report["passThroughAsJoined"] = json!(self.joined); }
        if !self.buried.is_empty() { report["passThroughAsBuried"] = json!(self.buried); }
        if let Some(dir) = out.filter(|_| !pushed.is_empty()) {
            std::fs::create_dir_all(dir)?;
            let to = dir.join("contact.png");
            self.draw(x, seen, &shown, [&after, &was_name], &pushed.iter().take(3).map(|p| (p.1, p.2, p.3)).collect::<Vec<_>>())?.save(&to)?;
            report["sheet"] = json!(to);
        }
        Ok((report, (!next.is_empty()).then(|| next.join(" "))))
    }

    /// The hardest pushes: the shapes that were solved, the skin then, and the skin of the clip as it was.
    fn draw(&self, x: &On_, seen: &After, shown: &Shown, clips: [&str; 2], pushes: &[(usize, usize, Option<(usize, usize)>)]) -> Result<Image> {
        let l = &self.level;
        let opts = Options { width: 320, height: 260, ground: false, ..Default::default() };
        let mut tiles = vec![];
        for (f, i, on) in pushes {
            let t = 0.5 * (seen.times[*f] + seen.times[f + 1]);
            let (q, p) = super::pose(x.asset, seen.clip, t).0.world_all();
            let part = |f: usize| if self.piece[l.led[f] as usize].is_some_and(|j| j == *i) { Some(PINK) } else if on.is_some_and(|o| l.led[f] as usize == o.1 && l.groups[o.0].1.contains(&l.part[f])) { Some(BLUE) } else { None };
            let (mut shapes, mut mid, mut n) = (RenderMesh::default(), [0.0; 3], 0.0);
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for s in &self.shapes {
                let hot = if s.piece == Some(*i) { Some(PINK) } else if Some((s.part, s.bone)) == *on { Some(BLUE) } else { None };
                let b = s.piece.map_or(s.bone, |i| x.heavy[i]);
                let Some((v, tris)) = gb_physics::shell(&s.solid.corners) else { continue };
                let v: Vec<V3> = v.iter().map(|c| add(scale(p[b], x.s), quat_rotate(q[b], *c))).collect();
                if s.piece == Some(*i) { for p in &v { mid = add(mid, *p); n += 1.0; for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } } }
                for t in tris {
                    let c = t.map(|k| v[k as usize]);
                    let flat = norm(cross(sub(c[1], c[0]), sub(c[2], c[0])));
                    for c in c { shapes.indices.push((shapes.positions.len() / 3) as u32); shapes.positions.extend(c.map(|x| x as f32)); shapes.normals.extend(flat.map(|x| x as f32)); shapes.colors.extend(hot.unwrap_or(CLAY)); }
                }
            }
            let target = scale(mid, 1.0 / f64::max(n, 1.0));
            // From the side it hangs on, else from the creature's left, and a little above.
            let from = if target[0].abs() > 0.02 * l.mesh.height() { target[0].signum() } else { 1.0 };
            let d = 1.1 * len(sub(hi, lo)).max(0.12 * l.mesh.height()) / 15f64.to_radians().sin();
            let cam = Camera { eye: add(target, scale(norm([from, 0.25, 0.25]), d)), target, fov_deg: 30.0, near: 0.02 * d, far: 20.0 * d };
            let skin = |clip: &str| -> Result<Image> { Ok(render(&dressed(l, &shown.pose(0, Some((clip, t)))?, &|f| Some(part(f).unwrap_or(CLAY))), &cam, &opts)) };
            tiles.push((format!("shapes {t:.2}s"), render(&[shapes], &cam, &opts)));
            tiles.push((format!("skin {t:.2}s"), skin(clips[0])?));
            tiles.push((format!("before {t:.2}s"), skin(clips[1])?));
        }
        Ok(contact_sheet(&tiles, 3, Some("Hardest pushes: what swings (pink) and what it hits (blue)")))
    }
}

/// The saved clip and the one it was made from.
pub struct After<'a> { pub before: &'a Clip, pub clip: &'a Clip, pub times: &'a [f64], pub grounded: &'a (dyn Fn(f64) -> bool + Sync) }
