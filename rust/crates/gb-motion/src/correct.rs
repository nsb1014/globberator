//! `motion.corrections`: small extra turns of a few joints, added to a finished
//! clip before links, shapes and loose skin answer to it. `motion clear` writes
//! them, and they can be edited by hand. A limb's root that glides can be sent a little
//! further along its way too, in `glides`, and the whole body in `moves`. The clip they correct stays as it was.
use crate::clip::{Channel, Clip, Track};
use gb_core::diagnostic::{pointer, Diagnostic};
use gb_core::math::*;
use gb_rig::Asset;
use serde_json::{json, Value};
use gb_core::field_fact::{FieldFact, FieldGroup};

const CORRECTION_FIELDS: &[FieldFact] = &[
    FieldFact::new("id", "Required nonempty unique correction id."),
    FieldFact::new("clip", "Required declared clip name. Corrections apply to the named baked clip in list order before links, shapes and loose skin, without editing its source tracks."),
    FieldFact::with_example("bones", "Map of bone names to additive rotation curves; required unless nonempty glides or moves field supplied. Rotation vector along parent axes, magnitude in degrees, not Euler angles.", r#"{"tail":[[0,0,0,0],[0.5,0,10,0],[1,0,0,0]]}"#),
    FieldFact::with_example("glides", "Optional map of the limb's first bone named in rig.glides to additive along/across recipe-unit distances; clamped to declared glide range. Spineless clips cannot glide.", r#"{"leg_L":[[0,0,0],[1,0.01,0]]}"#),
    FieldFact::with_example("moves", "Optional map of bone names to additive translation curves along parent axes, in recipe units. Uses actual declared translation/slide authority.", r#"{"core":[[0,0,0,0],[1,0,0.01,0]]}"#),
    FieldFact::new("amount", "Scale all curves by number 0..1, default 1."),
    FieldFact::new("note", "Optional annotation; accepted and not evaluated."),
];
const BONE_ROWS: &[FieldFact] = &[
    FieldFact::with_example("NAME", "Exact bone name (not glide carrier). Nonempty finite [[seconds,x,y,z],...] rotation-vector rows in degrees; increasing nonnegative times, last <=clip duration (clock tolerance 1e-4*max(duration,1) s). Full-span looping curves require matching end values within 1e-6. Smooth cubic between keys; holds endpoints outside keyed span. Actual joint rotation authority applies.", "[[0,0,0,0],[1,0,0,0]]"),
];
const GLIDE_ROWS: &[FieldFact] = &[
    FieldFact::with_example("NAME", "Exact first bone named in rig.glides, not its carrier. Nonempty finite [[seconds,along,across],...] recipe-unit additive distances; same timing, interpolation and full-loop endpoint limits as bones.NAME. Clamps declared glide range; zero-range coordinates must not move.", "[[0,0,0],[1,0,0]]"),
];
const MOVE_ROWS: &[FieldFact] = &[
    FieldFact::with_example("NAME", "Exact bone name, not glide carrier. Nonempty finite [[seconds,x,y,z],...] recipe-unit additive translation along parent axes; same timing, interpolation and full-loop endpoint limits as bones.NAME. Must respect declared translation range or linear slide axis; final joint authority checked.", "[[0,0,0,0],[1,0,0,0]]"),
];
pub(crate) fn field_groups() -> Vec<FieldGroup> {
    vec![
        FieldGroup::new("motion.corrections", CORRECTION_FIELDS),
        FieldGroup::new("motion.corrections.bones", BONE_ROWS),
        FieldGroup::new("motion.corrections.glides", GLIDE_ROWS),
        FieldGroup::new("motion.corrections.moves", MOVE_ROWS),
    ]
}

#[cfg(test)]
mod field_tests {
    use super::*;
    #[test]
    fn correction_lookup_matches_accepted_keys_and_rows() {
        let recipe = gb_core::Recipe(json!({"motion":{"corrections":[{
            "id":"c","clip":"walk","bones":{"tail":[[0,0,0,0],[1,0,1,0]]},
            "glides":{"leg_L":[[0,0,0],[1,0.01,0]]},"moves":{"core":[[0,0,0,0],[1,0,0.01,0]]},
            "amount":0.5,"note":"test"
        }]}}));
        let fields = &recipe.0["motion"]["corrections"][0];
        assert_eq!(fields.as_object().unwrap().len(), CORRECTION_FIELDS.len());
        assert!(CORRECTION_FIELDS.iter().all(|f| fields.get(f.key).is_some()));
        let c = read(&recipe).unwrap();
        assert_eq!(c[0].bones[0].1[1], [1.,0.,1.,0.]);
        assert_eq!(c[0].glides[0].1[1], [1.,0.01,0.,0.]);
        assert_eq!(c[0].moves[0].1[1], [1.,0.,0.01,0.]);
        let mut invalid = recipe.clone();
        invalid.0["motion"]["corrections"][0]["unknown"] = json!(true);
        let e=read(&invalid).unwrap_err(); let d=e.downcast_ref::<Diagnostic>().unwrap(); assert_eq!((d.code,d.path.as_str()),("motion.correctionField","/motion/corrections/0/unknown")); assert_eq!(d.received,Some(json!("unknown"))); assert!(d.allowed["enum"].as_array().unwrap().iter().any(|v|v=="amount"));
        for group in field_groups() { for field in group.fields {
            assert!(!field.fact.is_empty());
            if let Some(example) = field.example { serde_json::from_str::<Value>(example).unwrap(); }
        } }
    }
}

/// How far a joint is turned over time: a vector along the axis it turns about,
/// as long as the turn, at a few times. It passes smoothly through each.
#[derive(Clone, Debug)]
pub struct Curve { pub times: Vec<f64>, pub keys: Vec<V3>, /// It ends where it begins, and goes on round.
    pub round: bool }

impl Curve {
    /// How much each key counts at time `t`. The curve is their sum.
    pub fn shares(times: &[f64], round: bool, t: f64) -> Vec<(usize, f64)> {
        let n = times.len();
        let k = times.partition_point(|x| *x <= t);
        if k == 0 { return vec![(0, 1.0)]; }
        if k == n { return vec![(n - 1, 1.0)]; }
        let (a, h) = (k - 1, times[k] - times[k - 1]);
        let u = (t - times[a]) / h;
        // The slope at a key is that of the line between its neighbours. It rests at the two ends.
        let slope = |i: usize| -> Vec<(usize, f64)> {
            let (p, q, d) = if i > 0 && i + 1 < n { (i - 1, i + 1, times[i + 1] - times[i - 1]) }
                else if round && n > 2 { (n - 2, 1, times[1] - times[0] + times[n - 1] - times[n - 2]) } else { return vec![] };
            vec![(q, 1.0 / d), (p, -1.0 / d)]
        };
        let mut out = vec![(a, (1.0 + 2.0 * u) * (1.0 - u) * (1.0 - u)), (k, u * u * (3.0 - 2.0 * u))];
        for (i, by) in [(a, u * (1.0 - u) * (1.0 - u) * h), (k, u * u * (u - 1.0) * h)] { out.extend(slope(i).into_iter().map(|(j, s)| (j, s * by))); }
        out
    }

    pub fn at(&self, t: f64) -> V3 { Self::shares(&self.times, self.round, t).into_iter().fold([0.0; 3], |v, (k, s)| add(v, scale(self.keys[k], s))) }
}

/// One row of `motion.corrections`.
#[derive(Clone, Debug)]
pub struct Correction { pub id: String, pub clip: String, pub amount: f64, pub bones: Vec<(String, Vec<[f64; 4]>)>,
    /// How much further along and across a limb's root glides.
    pub glides: Vec<(String, Vec<[f64; 4]>)>,
    /// How much further a bone goes, along the axes of its parent.
    pub moves: Vec<(String, Vec<[f64; 4]>)>, pub path: String }

fn wrong(code:&'static str,id:&str,path:String,message:impl Into<String>,received:Option<Value>,allowed:Value)->anyhow::Error { Diagnostic::error(code,id,path,message,received,allowed).into() }
fn keys_schema(width:usize)->Value { json!({"type":"array","minItems":1,"items":{"type":"array","minItems":width,"maxItems":width,"items":{"type":"number"}},"description":"Nonnegative increasing times and finite values"}) }

/// The rows as written, in their order.
pub fn read(recipe: &gb_core::Recipe) -> anyhow::Result<Vec<Correction>> {
    let Some(rows) = recipe.get("motion").get("corrections") else { return Ok(vec![]) };
    let rows = rows.as_array().ok_or_else(|| wrong("motion.correctionsType","corrections", "/motion/corrections".into(), "corrections is a list",Some(rows.clone()),json!({"type":"array"})))?;
    let mut out: Vec<Correction> = vec![];
    for (i, row) in rows.iter().enumerate() {
        let path = format!("/motion/corrections/{i}");
        let id = row["id"].as_str().filter(|s| !s.is_empty()).ok_or_else(|| wrong("motion.correctionId","corrections", format!("{path}/id"), "a correction needs an id",row.get("id").cloned(),json!({"type":"string","minLength":1})))?;
        if out.iter().any(|c| c.id == id) { return Err(wrong("motion.correctionIdDuplicate",id, format!("{path}/id"), "two corrections have this id",Some(json!(id)),json!({"not":{"enum":out.iter().map(|c|&c.id).collect::<Vec<_>>() }}))); }
        for k in row.as_object().unwrap().keys() {
            if !CORRECTION_FIELDS.iter().any(|f| f.key == k.as_str()) { return Err(wrong("motion.correctionField",id, format!("{path}/{}", pointer(k)), format!("{k:?} is not a field of a correction"),Some(json!(k)),json!({"enum":CORRECTION_FIELDS.iter().map(|f|f.key).collect::<Vec<_>>() }))); }
        }
        let clip = row["clip"].as_str().ok_or_else(|| wrong("motion.correctionClip",id, format!("{path}/clip"), "a correction names its clip",row.get("clip").cloned(),json!({"type":"string"})))?;
        let amount = match row.get("amount") { None => 1.0, Some(a) => a.as_f64().filter(|a| (0.0..=1.0).contains(a)).ok_or_else(|| wrong("motion.correctionAmount",id, format!("{path}/amount"), "amount goes from 0 to 1",Some(a.clone()),json!({"type":"number","minimum":0,"maximum":1})))? };
        let glides = match row.get("glides") {
            None => vec![],
            Some(g) => g.as_object().ok_or_else(|| wrong("motion.correctionGlides",id, format!("{path}/glides"), "glides holds how much further each limb's root goes",Some(g.clone()),json!({"type":"object","additionalProperties":keys_schema(3)})))?.iter().map(|(b, keys)| {
                let keys: Vec<[f64; 3]> = serde_json::from_value(keys.clone()).ok()
                    .filter(|k: &Vec<[f64; 3]>| !k.is_empty() && k[0][0] >= 0.0 && k.windows(2).all(|w| w[1][0] > w[0][0]) && k.iter().flatten().all(|x| x.is_finite()))
                    .ok_or_else(|| wrong("motion.correctionRows",id, format!("{path}/glides/{}", pointer(b)), "expected [[seconds, along, across], ...] with the times going up",Some(keys.clone()),keys_schema(3)))?;
                Ok((b.clone(), keys.iter().map(|k| [k[0], k[1], k[2], 0.0]).collect()))
            }).collect::<anyhow::Result<_>>()?,
        };
        let none = json!({});
        let bones = row.get("bones").unwrap_or(if glides.is_empty() && row.get("moves").is_none() { &Value::Null } else { &none }).as_object().ok_or_else(|| wrong("motion.correctionBones",id, format!("{path}/bones"), "bones holds the turns of each bone",row.get("bones").cloned(),json!({"type":"object","additionalProperties":keys_schema(4)})))?;
        let rows = |kind: &str, rows: &serde_json::Map<String, Value>| rows.iter().map(|(b, keys)| {
            let keys: Vec<[f64; 4]> = serde_json::from_value(keys.clone()).ok()
                .filter(|k: &Vec<[f64; 4]>| !k.is_empty() && k[0][0] >= 0.0 && k.windows(2).all(|w| w[1][0] > w[0][0]) && k.iter().flatten().all(|x| x.is_finite()))
                .ok_or_else(|| wrong("motion.correctionRows",id, format!("{path}/{kind}/{}", pointer(b)), "expected [[seconds, x, y, z], ...] with the times going up",Some(keys.clone()),keys_schema(4)))?;
            Ok((b.clone(), keys))
        }).collect::<anyhow::Result<Vec<_>>>();
        let bones = rows("bones", bones)?;
        let moves = match row.get("moves") {
            None => vec![],
            Some(m) => rows("moves", m.as_object().ok_or_else(|| wrong("motion.correctionMoves",id, format!("{path}/moves"), "moves holds how much further each bone goes",Some(m.clone()),json!({"type":"object","additionalProperties":keys_schema(4)})))?)?,
        };
        out.push(Correction { id: id.into(), clip: clip.into(), amount, bones, glides, moves, path });
    }
    Ok(out)
}

/// The bone and curve of each joint a row turns, for a clip of this length.
pub fn curves(asset: &Asset, c: &Correction, duration: f64, looped: bool) -> anyhow::Result<Vec<(usize, Curve)>> {
    c.bones.iter().map(|b| ("bones", b)).chain(c.glides.iter().map(|g| ("glides", g))).map(|x| curve(asset, c, duration, looped, x)).collect()
}

/// The bone and curve of each that a row moves, for a clip of this length.
pub fn moves(asset: &Asset, c: &Correction, duration: f64, looped: bool) -> anyhow::Result<Vec<(usize, Curve)>> { c.moves.iter().map(|m| curve(asset, c, duration, looped, ("moves", m))).collect() }

fn curve(asset: &Asset, c: &Correction, duration: f64, looped: bool, (kind, (name, keys)): (&str, &(String, Vec<[f64; 4]>))) -> anyhow::Result<(usize, Curve)> {
        let at = format!("{}/{kind}/{}", c.path, pointer(name));
        let bone = *asset.bone_index.get(name).ok_or_else(|| anyhow::Error::from(Diagnostic::error("rig.orphanBinding", name, at.clone(), "no bone has this name",Some(json!(name)),json!({"enum":asset.bones.iter().map(|b|&b.name).collect::<Vec<_>>() }))))?;
        // What a glide moves is the extra bone that carries the limb.
        let bone = if kind != "glides" { bone } else {
            asset.layout.glides.iter().find(|g| g.bone == *name).map(|g| asset.bone_index[&g.carrier]).ok_or_else(|| wrong("motion.correctionGlide",&c.id, at.clone(), format!("{name} does not glide"),Some(json!(name)),json!({"enum":asset.layout.glides.iter().map(|g|&g.bone).collect::<Vec<_>>() })))?
        };
        if kind != "glides" && asset.layout.glides.iter().any(|g| g.carrier == *name) { return Err(wrong("motion.correctionCarrier",&c.id, at, format!("{name} is placed by a glide"),Some(json!(name)),json!({"not":{"enum":asset.layout.glides.iter().map(|g|&g.carrier).collect::<Vec<_>>() }}))); }
        // The file's own clock is in 32 bits.
        let near = |a: f64, b: f64| (a - b).abs() < 1e-4 * duration.max(1.0);
        let (first, last) = (keys[0], keys[keys.len() - 1]);
        if last[0] > duration && !near(last[0], duration) { return Err(wrong("motion.correctionTime",&c.id,format!("{at}/{}/0",keys.len()-1),format!("a key at {} s is past the clip end", last[0]),Some(json!(last[0])),json!({"type":"number","exclusiveMaximum":duration+1e-4*duration.max(1.)}))); }
        let whole = near(first[0], 0.0) && near(last[0], duration);
        let same = (1..4).all(|k| (first[k] - last[k]).abs() < 1e-6);
        if looped && whole && !same { return Err(wrong("motion.correctionLoop",&c.id,format!("{at}/{}",keys.len()-1),format!("{} loops, so its first and last keys must be the same", c.clip),Some(json!(last)),json!({"description":"Last and first coordinates differ by less than 1e-6","x-firstCoordinates":first[1..]}))); }
        let turn = if kind == "bones" { std::f64::consts::PI / 180.0 } else { 1.0 } * c.amount;
        Ok((bone, Curve { times: keys.iter().map(|k| k[0]).collect(), keys: keys.iter().map(|k| [k[1] * turn, k[2] * turn, k[3] * turn]).collect(), round: looped && whole }))
}

/// Turn the joints of a clip by these curves, about the axes of each bone's parent. The
/// curve of a bone that carries a limb is how much further it glides, within its range.
pub fn turn(asset: &Asset, clip: &mut Clip, curves: &[(usize, Curve)]) {
    // Turns of the limb itself move its foot on purpose. Nothing else is meant to.
    if !asset.layout.glides.is_empty() && !clip.glides.is_empty() {
        let mut before = clip.before.take().unwrap_or_else(|| Box::new(clip.clone()));
        let own: Vec<usize> = asset.layout.glides.iter().map(|g| asset.bone_index[&g.bone]).collect();
        turns(&mut before, curves.iter().filter(|c| std::iter::successors(Some(c.0), |&b| asset.bones[b].parent).any(|b| own.contains(&b))));
        clip.before = Some(before);
    }
    for (bone, curve) in curves {
        if let Some(k) = asset.layout.glides.iter().position(|g| asset.bone_index[&g.carrier] == *bone) {
            if clip.glides.is_empty() { clip.glides = crate::glides::still(asset, clip.times.len()); }
            let g = &asset.layout.glides[k];
            let range = g.range;
            let mut past = (0.0, 0.0);
            for (at, t) in clip.glides[k].iter_mut().zip(&clip.times) {
                let v = curve.at(*t as f64);
                for c in 0..2 {
                    let to = at.at[c] as f64 + v[c];
                    at.at[c] = clamp(to, range[c][0], range[c][1]) as f32;
                    let over = (to - at.at[c] as f64).abs();
                    if over > past.0 { past = (over, *t as f64); }
                }
            }
            if past.0 > 1e-5 && past.0 > clip.report["glides"][&g.bone]["cutShort"]["by"].as_f64().unwrap_or(0.0) { clip.report["glides"][&g.bone]["cutShort"] = json!({"by": round_dp(past.0, 5), "time": round_dp(past.1, 4)}); }
        }
    }
    turns(clip, curves.iter().filter(|c| !asset.layout.glides.iter().any(|g| asset.bone_index[&g.carrier] == c.0)));
}

/// Move the bones of a clip by these curves, along the axes of each bone's parent.
pub fn shift(asset: &Asset, clip: &mut Clip, curves: &[(usize, Curve)]) {
    for (bone, curve) in curves {
        let at = clip.tracks.iter().position(|t| t.bone == *bone && matches!(t.channel, Channel::Translation(_))).unwrap_or_else(|| {
            let b = &asset.bones[*bone];
            let rest = b.parent.map_or(b.rest, |p| sub(b.rest, asset.bones[p].rest)).map(|x| x as f32);
            clip.tracks.push(Track { bone: *bone, channel: Channel::Translation(vec![rest; clip.times.len()]) });
            clip.tracks.len() - 1
        });
        let Channel::Translation(p) = &mut clip.tracks[at].channel else { unreachable!() };
        for (p, t) in p.iter_mut().zip(&clip.times) { *p = add(p.map(f64::from), curve.at(*t as f64)).map(|x| x as f32); }
    }
}

fn turns<'a>(clip: &mut Clip, curves: impl Iterator<Item = &'a (usize, Curve)>) {
    for (bone, curve) in curves {
        let at = clip.tracks.iter().position(|t| t.bone == *bone && matches!(t.channel, Channel::Rotation(_))).unwrap_or_else(|| {
            clip.tracks.push(Track { bone: *bone, channel: Channel::Rotation(vec![[0.0, 0.0, 0.0, 1.0]; clip.times.len()]) });
            clip.tracks.len() - 1
        });
        let Channel::Rotation(q) = &mut clip.tracks[at].channel else { unreachable!() };
        for (q, t) in q.iter_mut().zip(&clip.times) {
            let v = curve.at(*t as f64);
            let angle = len(v);
            if angle > 1e-12 { *q = quat_normalize(quat_mul(quat_axis_angle(scale(v, 1.0 / angle), angle), q.map(f64::from))).map(|x| x as f32); }
        }
    }
}

/// Add every row of the recipe to the clip it names, and say so in the clip's report.
pub fn apply(asset: &Asset, recipe: &gb_core::Recipe, clips: &mut [Clip]) -> anyhow::Result<()> {
    let rows=read(recipe)?;
    if rows.is_empty(){return Ok(());}
    let table=gb_rig::joint_limits::JointTable::new(asset,recipe)?;
    for clip in clips {
        for c in &rows {
            if c.clip != clip.name { continue; }
            let turns = curves(asset, c, clip.duration, clip.report["loop"] != json!(false))?;
            let moved=moves(asset,c,clip.duration,clip.report["loop"]!=json!(false))?;
            for (b,k) in &turns{
                let row=&table.rows[*b];
                if let Some(g)=&row.surface_glide{
                    for t in &clip.times{
                        let v=k.at(*t as f64);
                        anyhow::ensure!((0..2).all(|i|g.range[i]!=[0.,0.]||v[i].abs()<=1e-6),
                            "motion.jointIntent: clip {} correction {} requests a zero-range glide coordinate on {}",
                            clip.name,c.id,row.name);
                    }
                }else if crate::intent::zero_rotation(row){
                    for (t,v) in k.times.iter().zip(&k.keys){
                        let angle=len(*v);
                        anyhow::ensure!(angle.to_degrees()<=1e-4,
                            "motion.jointIntent {}: clip {} correction {} requests nonzero rotation of {} at {}s with zero allowed rotation; per-bone rotation declarations are in rig.constraints.BONE",
                            crate::intent::rotation_path(row),clip.name,c.id,row.name,t);
                    }
                }
            }
            for (b,k) in &moved{
                let row=&table.rows[*b];
                for (t,v) in k.times.iter().zip(&k.keys){
                    if let Some(slide)=&row.linear_slide{
                        let off=len(sub(*v,scale(slide.axis_rest_world,dot(slide.axis_rest_world,*v))));
                        anyhow::ensure!(off<=1e-6,"motion.jointIntent {}: correction {} moves {} off its declared linear slide",
                            slide.source,c.id,row.name);
                    }else{crate::intent::requested_translation(row,*v,false,&clip.name,*t)?;}
                }
            }
            turn(asset,clip,&turns);
            shift(asset,clip,&moved);
            let glide = |b: usize| asset.layout.glides.iter().find(|g| asset.bone_index[&g.carrier] == b);
            let far: serde_json::Map<String, Value> = turns.iter().filter_map(|(b, k)| Some((glide(*b)?.bone.clone(), json!(round_dp(clip.times.iter().map(|t| len(k.at(*t as f64))).fold(0.0, f64::max), 5))))).collect();
            let most: serde_json::Map<String, Value> = turns.iter().filter(|t| glide(t.0).is_none()).map(|(b, k)| (asset.bones[*b].name.clone(), json!(round_dp(clip.times.iter().map(|t| len(k.at(*t as f64))).fold(0.0, f64::max).to_degrees(), 2)))).collect();
            if clip.report["corrections"].is_null() { clip.report["corrections"] = json!([]); }
            let mut told = json!({"id": c.id, "mostDeg": most});
            if !far.is_empty() { told["furthest"] = json!(far); }
            if !moved.is_empty() { told["moved"] = json!(moved.iter().map(|(b, k)| (asset.bones[*b].name.clone(), json!(round_dp(clip.times.iter().map(|t| len(k.at(*t as f64))).fold(0.0, f64::max), 5)))).collect::<serde_json::Map<_, _>>()); }
            clip.report["corrections"].as_array_mut().unwrap().push(told);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_passes_through_its_keys_rests_at_its_ends_and_goes_round_without_a_step() {
        let times = vec![0.0, 0.2, 0.5, 0.6, 1.0];
        let keys: Vec<V3> = [1.0, 3.0, -2.0, 0.5, 1.0].map(|x| [x, 2.0 * x, 0.0]).to_vec();
        for round in [false, true] {
            let c = Curve { times: times.clone(), keys: keys.clone(), round };
            for (t, k) in times.iter().zip(&keys) { assert!(len(sub(c.at(*t), *k)) < 1e-12); }
            let speed = |t: f64| (c.at(t + 1e-6)[0] - c.at(t - 1e-6)[0]) / 2e-6;
            let (a, b) = (speed(2e-6), speed(1.0 - 2e-6));
            if round { assert!((a - b).abs() < 1e-3 && a.abs() > 0.1, "{a} {b}"); } else { assert!(a.abs() < 1e-3 && b.abs() < 1e-3, "{a} {b}"); }
            // As fast on one side of a key as on the other.
            for t in &times[1..4] { assert!((speed(t - 2e-6) - speed(t + 2e-6)).abs() < 1e-2); }
        }
    }
}
