//! `try --paths`: one picture per view of a whole clip. The first pose is
//! solid, later ones are ghosts at equal times, and each named foot, limb end
//! or bone leaves the path it takes.
use crate::render::Source;
use anyhow::{bail, Result};
use gb_core::math::*;
use gb_motion::Clip;
use gb_render::{render, Camera, Image, Options};
use gb_rig::Asset;
use serde_json::{json, Value};

/// Seconds between the small dots.
const STEP: f64 = 1.0 / 30.0;
/// Samples of the line from one dot to the next.
const FINE: usize = 4;
/// Told apart by lightness as well as hue, on clay and on the background.
const COLORS: [[u8; 3]; 6] = [[213, 60, 20], [20, 80, 190], [0, 125, 85], [150, 40, 140], [120, 80, 0], [20, 20, 20]];
const EARLIER: [u8; 3] = [255, 255, 255];

/// One followed point: the bone that carries it and where it is at rest.
struct Point { name: String, bone: usize, rest: V3 }

/// Named points, both sides of a pair: a limb's contact with the ground or
/// its far end, a part's or a bone's far end.
fn points(asset: &Asset, names: &[String]) -> Result<Vec<Point>> {
    let (heads, tails, owner) = crate::diag::bone_frames(asset);
    // A last bone ends where its skin is farthest from the joint, which need
    // not be the way its parent points.
    let end = |b: usize| {
        if asset.bones.iter().any(|c| c.parent == Some(b)) { return tails[b]; }
        let skin: Vec<(V3, f64)> = (0..owner.len()).filter(|&v| owner[v] == b)
            .map(|v| { let p = [0, 1, 2].map(|k| asset.positions[3 * v + k] as f64); (p, len(sub(p, heads[b]))) }).collect();
        let far = skin.iter().map(|x| x.1).fold(0.0, f64::max);
        let tip: Vec<V3> = skin.iter().filter(|x| x.1 >= 0.95 * far).map(|x| x.0).collect();
        if far == 0.0 { tails[b] } else { scale(tip.iter().fold([0.0; 3], |a, &p| add(a, p)), 1.0 / tip.len() as f64) }
    };
    let mut out: Vec<Point> = vec![];
    for name in names {
        let before = out.len();
        for (_, l) in &asset.layout.limbs {
            let full = format!("{}{}", l.uid, l.suffix);
            if (*name != l.uid && *name != full) || out.iter().any(|p| p.name == full) { continue; }
            let Some(&bone) = l.tip_bone.as_ref().or(l.bones.last()).and_then(|b| asset.bone_index.get(b)) else { continue };
            let contact = asset.contacts.iter().find(|(k, _)| k.strip_prefix(&full).is_some_and(|r| r.starts_with('.'))).map(|c| c.1);
            out.push(Point { name: full, bone, rest: contact.unwrap_or_else(|| end(bone)) });
        }
        if out.len() == before {
            for n in [name.clone(), format!("{name}_L"), format!("{name}_R")] {
                if let Some(&bone) = asset.bone_index.get(&n) { if out.iter().all(|p| p.name != n) { out.push(Point { name: n, bone, rest: end(bone) }); } }
            }
        }
        if out.len() == before && !names.iter().take_while(|n| *n != name).any(|n| name.starts_with(n.as_str())) {
            let mut limbs: Vec<&str> = asset.layout.limbs.iter().map(|l| l.1.uid.as_str()).collect();
            limbs.dedup();
            bail!("--paths: no limb, part or bone {name}. Limbs: {}. Bones: {}", limbs.join(", "), asset.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", "));
        }
    }
    if out.len() > COLORS.len() { bail!("--paths draws at most {} paths, and these are {}: {}", COLORS.len(), out.len(), out.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")); }
    Ok(out)
}

/// Every path of a clip: each point at every step of time.
pub struct Paths { names: Vec<String>, times: Vec<f64>, at: Vec<Vec<V3>> }

impl Paths {
    pub fn new(src: &Source, clip: &str, names: &[String]) -> Result<Self> {
        let Source::Asset { asset, clips } = src else { bail!("--paths needs a recipe") };
        let clip: &Clip = clips.iter().find(|c| c.name == clip).ok_or_else(|| anyhow::anyhow!("no clip {clip}"))?;
        let points = points(asset, names)?;
        let n = (clip.duration / STEP).round().max(1.0) as usize * FINE;
        let times: Vec<f64> = (0..=n).map(|i| clip.duration * i as f64 / n as f64).collect();
        let mut at = vec![vec![]; points.len()];
        for &t in &times {
            let (turn, place) = gb_motion::pose_at(asset, Some(clip), t);
            for (p, path) in points.iter().zip(&mut at) {
                let (m, v) = (&turn[p.bone], sub(p.rest, asset.bones[p.bone].rest));
                path.push(add(place[p.bone], [0, 1, 2].map(|r| m[r] * v[0] + m[3 + r] * v[1] + m[6 + r] * v[2])));
            }
        }
        Ok(Paths { names: points.into_iter().map(|p| p.name).collect(), times, at })
    }

    /// How far each point ranges, and when it is fastest.
    pub fn report(&self) -> Value {
        let round = |x: f64| (1e4 * x).round() / 1e4;
        Value::Object(self.names.iter().zip(&self.at).map(|(name, p)| {
            let size = [0, 1, 2].map(|k| round(p.iter().map(|q| q[k]).fold(f64::MIN, f64::max) - p.iter().map(|q| q[k]).fold(f64::MAX, f64::min)));
            let speed = |i: usize| len(sub(p[i + 1], p[i])) / (self.times[i + 1] - self.times[i]);
            let top = (0..p.len() - 1).max_by(|&a, &b| speed(a).total_cmp(&speed(b)).then(b.cmp(&a))).unwrap();
            (name.clone(), json!({"size": size, "length": round(p.windows(2).map(|w| len(sub(w[1], w[0]))).sum()),
                "fastest": {"at": round(0.5 * (self.times[top] + self.times[top + 1])), "speed": round(speed(top))}}))
        }).collect())
    }

    fn all(&self) -> impl Iterator<Item = V3> + '_ { self.at.iter().flatten().copied() }

    fn draw(&self, img: &mut Image, cam: &Camera, color: Option<[u8; 3]>) {
        for (k, path) in self.at.iter().enumerate() {
            let c = color.unwrap_or(COLORS[k]);
            crate::motion_diagnose::polyline(img, cam, path, c);
            for &p in path.iter().step_by(FINE) { crate::motion_diagnose::dot_at(img, cam, p, 2, c); }
        }
    }
}

/// The box around a source through a clip and its paths, for a camera that
/// keeps all of it in the picture.
pub fn bounds(src: &Source, clip: &str, paths: &Paths, times: &[f64]) -> Result<(V3, V3)> {
    let (mut lo, mut hi) = src.scene(None, 0.0, None)?.bounds();
    let mut take = |a: V3, b: V3| for k in 0..3 { lo[k] = lo[k].min(a[k]); hi[k] = hi[k].max(b[k]); };
    for &t in times { let (a, b) = src.scene(Some(clip), t, None)?.bounds(); take(a, b); }
    for p in paths.all() { take(p, p); }
    Ok((lo, hi))
}

/// The picture: `earlier` is the path before an edit, drawn thin and white below.
pub fn picture(src: &Source, clip: &str, paths: &Paths, earlier: Option<&Paths>, times: &[f64], cam: &Camera, w: usize, h: usize) -> Result<Image> {
    let opts = Options { width: w, height: h, ..Default::default() };
    let empty = render(&[], cam, &opts);
    let mut img = render(&src.scene(Some(clip), times[0], None)?.meshes, cam, &opts);
    // Later poses show faintly where the first one covers them, so that it stays readable.
    let solid: Vec<bool> = render(&src.scene(Some(clip), times[0], None)?.meshes, cam, &Options { shadows: false, ..opts.clone() }).px.iter().zip(&empty.px).map(|(a, b)| a != b).collect();
    for &t in times[1..].iter().rev() {
        let ghost = render(&src.scene(Some(clip), t, None)?.meshes, cam, &Options { shadows: false, ..opts.clone() });
        for (i, p) in ghost.px.iter().enumerate() {
            if *p == empty.px[i] { continue; }
            let show = if solid[i] { 0.12 } else { 0.35 };
            for k in 0..3 { img.px[i][k] = (img.px[i][k] as f64 * (1.0 - show) + p[k] as f64 * show).round() as u8; }
        }
    }
    if let Some(e) = earlier { e.draw(&mut img, cam, Some(EARLIER)); }
    paths.draw(&mut img, cam, None);
    // Where each point is in each drawn pose, numbered in order.
    // A number that would land on the last one is left out.
    let mut last = vec![None::<(i64, i64)>; paths.at.len()];
    for (n, &t) in times.iter().enumerate() {
        let i = (0..paths.times.len()).min_by(|&a, &b| (paths.times[a] - t).abs().total_cmp(&(paths.times[b] - t).abs())).unwrap();
        for (k, path) in paths.at.iter().enumerate() {
            if let Some((x, y)) = crate::motion_diagnose::dot_at(&mut img, cam, path[i], 4, COLORS[k]) {
                if x >= 0 && y >= 10 && last[k].is_none_or(|(a, b)| (x - a).abs() > 10 || (y - b).abs() > 10) { last[k] = Some((x, y)); img.text(x as usize + 6, y as usize - 10, &(n + 1).to_string(), 1, COLORS[k]); }
            }
        }
    }
    let mut x = 6;
    for (k, name) in paths.names.iter().enumerate() { img.text(x, h.saturating_sub(14), name, 1, COLORS[k]); x += 6 * name.len() + 14; }
    Ok(img)
}
