//! One deformation fault, diagnosed for an agent: the clip, interval, worst
//! sample, LOD, chain and mesh region; matched crops of the rest surface, the
//! weight overlay and the worst baked pose with its neighbouring samples; and
//! the indicators that separate a weight, geometry or motion cause.
//!
//! `--like` repeats an earlier diagnosis on another export of the same rig:
//! the same clip, sample times, LOD, rest-space region and camera, so one
//! edit, and its undo, can be measured against the baseline.
use crate::motion_audit::{audit, key_times, lod_skin, Tolerance};
use anyhow::{bail, Context, Result};
use gb_core::{math::*, Recipe};
use gb_render::scene::{GlbAsset, Scene};
use gb_render::raster::heat_ramp;
use gb_render::{contact_sheet, render, Camera, Image, Options};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

fn flat(s: &Scene) -> (Vec<V3>, Vec<[usize; 3]>) {
    let (mut p, mut t, mut base) = (vec![], vec![], 0);
    for m in &s.meshes {
        p.extend(m.positions.chunks(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]));
        t.extend(m.indices.chunks(3).map(|c| [base + c[0] as usize, base + c[1] as usize, base + c[2] as usize]));
        base += m.positions.len() / 3;
    }
    (p, t)
}

fn area(p: &[V3], t: &[usize; 3]) -> f64 {
    0.5 * len(cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]])))
}

fn centroid(p: &[V3], t: &[usize; 3]) -> V3 {
    scale(add(add(p[t[0]], p[t[1]]), p[t[2]]), 1. / 3.)
}

fn quantile(mut v: Vec<f64>, q: f64) -> f64 {
    if v.is_empty() {
        return 1.;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

fn base_name(bone: &str) -> &str {
    bone.strip_suffix("_L").or_else(|| bone.strip_suffix("_R")).unwrap_or(bone)
}

/// Pixel of a world point in a render made with `cam` (same model as the rasterizer).
fn pixel(img: &Image, cam: &Camera, p: V3) -> Option<(i64, i64)> {
    let fwd = norm(sub(cam.target, cam.eye));
    let right = norm(cross(fwd, [0., 1., 0.]));
    let up = cross(right, fwd);
    let o = sub(p, cam.eye);
    let depth = dot(o, fwd);
    if depth <= 1e-9 {
        return None;
    }
    let size = img.h as f64 * 0.5 / (0.5 * cam.fov_deg.to_radians()).tan() / depth;
    Some(((img.w as f64 * 0.5 + size * dot(o, right)).round() as i64, (img.h as f64 * 0.5 - size * dot(o, up)).round() as i64))
}

pub(crate) fn line(img: &mut Image, a: (i64, i64), b: (i64, i64), c: [u8; 3]) {
    let n = (a.0 - b.0).abs().max((a.1 - b.1).abs()).max(1);
    for k in 0..=n {
        let x = a.0 + (b.0 - a.0) * k / n;
        let y = a.1 + (b.1 - a.1) * k / n;
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if x + dx >= 0 && y + dy >= 0 {
                img.set((x + dx) as usize, (y + dy) as usize, c);
            }
        }
    }
}

pub(crate) fn polyline(img: &mut Image, cam: &Camera, pts: &[V3], c: [u8; 3]) {
    let px: Vec<_> = pts.iter().filter_map(|&p| pixel(img, cam, p)).collect();
    for w in px.windows(2) {
        line(img, w[0], w[1], c);
    }
}

/// A round dot, and its pixel when it is in front of the camera.
pub(crate) fn dot_at(img: &mut Image, cam: &Camera, p: V3, r: i64, c: [u8; 3]) -> Option<(i64, i64)> {
    let (x, y) = pixel(img, cam, p)?;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r && x + dx >= 0 && y + dy >= 0 {
                img.set((x + dx) as usize, (y + dy) as usize, c);
            }
        }
    }
    Some((x, y))
}

/// Bone parent names from the GLB node hierarchy.
fn parents(glb: &GlbAsset) -> HashMap<String, String> {
    let nodes = glb.glb.json["nodes"].as_array().cloned().unwrap_or_default();
    let mut out = HashMap::new();
    for n in &nodes {
        let Some(name) = n["name"].as_str() else { continue };
        for c in n["children"].as_array().into_iter().flatten() {
            if let Some(child) = c.as_u64().and_then(|i| nodes.get(i as usize)).and_then(|x| x["name"].as_str()) {
                out.insert(child.to_owned(), name.to_owned());
            }
        }
    }
    out
}

/// The bone's rotation relative to its parent, in degrees from the rest pose.
fn relative_rotation(glb: &GlbAsset, clip: Option<&str>, t: f64, bone: &str, parent: Option<&String>) -> Result<[[f64; 3]; 3]> {
    let joints = glb.joint_transforms(clip, t)?;
    let find = |n: &str| joints.iter().find(|j| j.name == n);
    let b = find(bone).with_context(|| format!("no bone {bone}"))?;
    let p = parent.and_then(|n| find(n));
    // R = P^T B with basis vectors as columns.
    let mut r = [[0.; 3]; 3];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, x) in row.iter_mut().enumerate() {
            *x = match p {
                Some(p) => dot(p.basis[i], b.basis[j]),
                None => b.basis[j][i],
            };
        }
    }
    Ok(r)
}

fn angle_between(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> f64 {
    // trace(A^T B)
    let mut tr = 0.;
    for i in 0..3 {
        for k in 0..3 {
            tr += a[k][i] * b[k][i];
        }
    }
    ((tr - 1.) / 2.).clamp(-1., 1.).acos().to_degrees()
}

struct Lod {
    rest: Vec<V3>,
    tris: Vec<[usize; 3]>,
    rest_area: Vec<f64>,
    owner: Vec<String>,
    names: Vec<String>,
    joints: Vec<[usize; 4]>,
    weights: Vec<[f64; 4]>,
}

impl Lod {
    fn load(glb: &GlbAsset, lod: usize) -> Result<Self> {
        let (names, joints, weights) = lod_skin(glb, lod)?;
        let (rest, tris) = flat(&glb.scene(lod, None, 0., false)?);
        let dominant: Vec<usize> = joints
            .iter()
            .zip(&weights)
            .map(|(js, ws)| js[(0..4).max_by(|&a, &b| ws[a].total_cmp(&ws[b])).unwrap()])
            .collect();
        let owner = tris
            .iter()
            .map(|t| {
                let (a, b, c) = (dominant[t[0]], dominant[t[1]], dominant[t[2]]);
                names.get(if b == c { b } else { a }).cloned().unwrap_or_default()
            })
            .collect();
        let rest_area = tris.iter().map(|t| area(&rest, t)).collect();
        Ok(Lod { rest, tris, rest_area, owner, names, joints, weights })
    }

    fn weight(&self, v: usize, bone: &str) -> f64 {
        (0..4).filter(|&k| self.names.get(self.joints[v][k]).is_some_and(|n| n == bone)).map(|k| self.weights[v][k]).sum()
    }

    fn scales(&self, posed: &[V3]) -> Vec<f64> {
        self.tris
            .iter()
            .enumerate()
            .map(|(i, t)| if self.rest_area[i] < 1e-12 { 1. } else { (area(posed, t) / self.rest_area[i]).sqrt() })
            .collect()
    }

    fn in_sphere(&self, c: V3, r: f64) -> Vec<usize> {
        (0..self.tris.len()).filter(|&i| self.rest_area[i] >= 1e-12 && len(sub(centroid(&self.rest, &self.tris[i]), c)) <= r).collect()
    }

    /// Longest edge squared over twice the area: 1.15 for an equilateral triangle.
    fn aspect(&self, i: usize) -> f64 {
        let t = &self.tris[i];
        let e = [len(sub(self.rest[t[1]], self.rest[t[0]])), len(sub(self.rest[t[2]], self.rest[t[1]])), len(sub(self.rest[t[0]], self.rest[t[2]]))];
        let m = e.iter().cloned().fold(0., f64::max);
        m * m / (2. * self.rest_area[i].max(1e-15))
    }

    /// Largest change of the bone's weight across one edge of the triangle.
    fn weight_jump(&self, i: usize, bone: &str) -> f64 {
        let t = &self.tris[i];
        let w = [self.weight(t[0], bone), self.weight(t[1], bone), self.weight(t[2], bone)];
        (w[0] - w[1]).abs().max((w[1] - w[2]).abs()).max((w[2] - w[0]).abs())
    }
}

fn region_stretch(glb: &GlbAsset, lod: &Lod, lod_index: usize, clip: &str, t: f64, region: &[usize]) -> Result<(f64, Vec<f64>, Vec<V3>)> {
    let (posed, _) = flat(&glb.scene(lod_index, Some(clip), t, false)?);
    let s = lod.scales(&posed);
    Ok((quantile(region.iter().map(|&i| s[i]).collect(), 0.95), s, posed))
}

fn colored(glb: &GlbAsset, lod_index: usize, clip: Option<&str>, t: f64, color: impl Fn(usize) -> [f32; 3]) -> Result<Scene> {
    let mut s = glb.scene(lod_index, clip, t, false)?;
    let mut base = 0;
    for m in &mut s.meshes {
        let n = m.positions.len() / 3;
        m.colors = (0..n).flat_map(|v| color(base + v)).collect();
        m.textures = None;
        base += n;
    }
    Ok(s)
}

/// Diagnose the worst deformation of `bones` (all bones when None) in `clips`,
/// or repeat `like`'s clip, samples, region and camera.
pub fn diagnose(
    glb: &GlbAsset,
    recipe: Option<&Recipe>,
    clips: Option<Vec<String>>,
    bones: Option<&[String]>,
    lod_index: Option<usize>,
    like: Option<&Value>,
    out: &Path,
) -> Result<Value> {
    gb_core::file_access::create_dir_all(out)?;
    let lod_index = like.and_then(|l| l["lod"].as_u64()).map(|x| x as usize).or(lod_index).unwrap_or(0);
    let lod = Lod::load(glb, lod_index)?;
    let lod_name = glb.mesh_nodes().get(lod_index).map(|n| n.1.clone()).context("no such LOD")?;
    // Locate: the clip, key and bone with the highest p99 stretch of its own triangles.
    let (clip, bone, times, worst_i, center, radius, threshold) = if let Some(l) = like {
        let clip = l["clip"].as_str().context("like: clip")?.to_owned();
        let bone = l["bone"].as_str().context("like: bone")?.to_owned();
        let times = key_times(glb, &clip)?;
        let worst_t = l["worstTime"].as_f64().context("like: worstTime")?;
        let wi = times.iter().enumerate().min_by(|a, b| (a.1 - worst_t).abs().total_cmp(&(b.1 - worst_t).abs())).unwrap().0;
        let c: V3 = serde_json::from_value(l["region"]["restCenter"].clone())?;
        (clip, bone, times, wi, c, l["region"]["restRadius"].as_f64().context("like: radius")?, l["interval"]["threshold"].as_f64().unwrap_or(1.3))
    } else {
        let names = clips.unwrap_or_else(|| glb.animation_names());
        let mut best: Option<(f64, String, String, usize, Vec<f64>)> = None;
        for name in &names {
            let times = key_times(glb, name)?;
            for (ti, &t) in times.iter().enumerate() {
                let (posed, _) = flat(&glb.scene(lod_index, Some(name), t, false)?);
                let s = lod.scales(&posed);
                let mut by: HashMap<&str, Vec<f64>> = HashMap::new();
                for (i, o) in lod.owner.iter().enumerate() {
                    if lod.rest_area[i] >= 1e-12 && bones.is_none_or(|b| b.iter().any(|x| x == o)) {
                        by.entry(o.as_str()).or_default().push(s[i]);
                    }
                }
                for (b, v) in by {
                    if v.len() < 4 {
                        continue;
                    }
                    let p = quantile(v, 0.99);
                    if best.as_ref().is_none_or(|x| p > x.0) {
                        best = Some((p, name.clone(), b.to_owned(), ti, times.clone()));
                    }
                }
            }
        }
        let (peak, clip, bone, wi, times) = best.context("no deformed triangles in the selected clips and bones")?;
        let (posed, _) = flat(&glb.scene(lod_index, Some(&clip), times[wi], false)?);
        let s = lod.scales(&posed);
        let threshold = 1. + 0.5 * (peak - 1.);
        let hot: Vec<usize> = (0..lod.tris.len()).filter(|&i| lod.owner[i] == bone && lod.rest_area[i] >= 1e-12 && s[i] >= threshold).collect();
        if hot.is_empty() {
            bail!("no triangle of {bone} stretches past {threshold:.3}");
        }
        let cs: Vec<V3> = hot.iter().map(|&i| centroid(&lod.rest, &lod.tris[i])).collect();
        let c = scale(cs.iter().fold([0.; 3], |a, &p| add(a, p)), 1. / cs.len() as f64);
        let r = cs.iter().map(|&p| len(sub(p, c))).fold(0., f64::max) * 1.1 + 1e-4;
        (clip, bone, times, wi, c, r, threshold)
    };
    let region = lod.in_sphere(center, radius);
    if region.is_empty() {
        bail!("the region holds no triangles on {lod_name}");
    }
    let n = times.len();
    let looped = n > 2;
    let prev = if worst_i > 0 { worst_i - 1 } else if looped { n - 2 } else { 0 };
    let next = if worst_i + 1 < n { worst_i + 1 } else if looped { 1 } else { n - 1 };
    // The region's stretch over every key: the interval around the worst key.
    let mut per_key = vec![];
    for &t in &times {
        per_key.push(region_stretch(glb, &lod, lod_index, &clip, t, &region)?.0);
    }
    let (mut a, mut b) = (worst_i, worst_i);
    while a > 0 && per_key[a - 1] >= threshold {
        a -= 1;
    }
    while b + 1 < n && per_key[b + 1] >= threshold {
        b += 1;
    }
    let (s_prev, _, _) = region_stretch(glb, &lod, lod_index, &clip, times[prev], &region)?;
    let (s_worst, scales_worst, posed_worst) = region_stretch(glb, &lod, lod_index, &clip, times[worst_i], &region)?;
    let (s_next, _, _) = region_stretch(glb, &lod, lod_index, &clip, times[next], &region)?;
    // Judge the triangles that stretch. The sphere around them also holds sound
    // skin, and on a wide seam most of it is, which would hide the cause.
    let stretched: Vec<usize> = region.iter().copied().filter(|&i| scales_worst[i] >= threshold).collect();
    let judged = if stretched.is_empty() { &region } else { &stretched };
    // Weights: how sharply the bone's weight changes across their edges,
    // against the rest of the bone's surface.
    let jumps = |set: &[usize]| quantile(set.iter().map(|&i| lod.weight_jump(i, &bone)).collect(), 0.5);
    let own: Vec<usize> = (0..lod.tris.len()).filter(|&i| lod.owner[i] == bone && lod.rest_area[i] >= 1e-12).collect();
    let (region_jump, bone_jump) = (jumps(judged), jumps(&own));
    let mut mix: HashMap<&str, f64> = HashMap::new();
    for &i in &region {
        for &v in &lod.tris[i] {
            for k in 0..4 {
                if let Some(nm) = lod.names.get(lod.joints[v][k]) {
                    *mix.entry(nm.as_str()).or_default() += lod.weights[v][k] / (3 * region.len()) as f64;
                }
            }
        }
    }
    let mut mix: Vec<(&str, f64)> = mix.into_iter().filter(|x| x.1 > 0.01).collect();
    mix.sort_by(|a, b| b.1.total_cmp(&a.1));
    // Geometry: thin rest triangles among them against the whole LOD.
    let all: Vec<usize> = (0..lod.tris.len()).filter(|&i| lod.rest_area[i] >= 1e-12).collect();
    let region_aspect = quantile(judged.iter().map(|&i| lod.aspect(i)).collect(), 0.5);
    let mesh_aspect = quantile(all.iter().map(|&i| lod.aspect(i)).collect(), 0.5);
    // Motion: the bone's rotation from rest and between neighbouring samples,
    // and what the audit finds on its chain in this clip.
    let parent = parents(glb);
    let rot = |t: Option<f64>| relative_rotation(glb, t.map(|_| clip.as_str()), t.unwrap_or(0.), &bone, parent.get(&bone));
    let (r_rest, r_prev, r_worst, r_next) = (rot(None)?, rot(Some(times[prev]))?, rot(Some(times[worst_i]))?, rot(Some(times[next]))?);
    let from_rest = angle_between(&r_rest, &r_worst);
    let step = angle_between(&r_prev, &r_worst).max(angle_between(&r_worst, &r_next));
    let mut chain = Value::Null;
    let mut chain_findings = vec![];
    if let Some(recipe) = recipe {
        let rig = gb_rig::assemble(recipe, &Default::default())?;
        if let Some((k, _)) = rig.layout.limbs.iter().find(|(_, l)| l.bones.iter().any(|x| x == &bone)) {
            chain = json!(k);
        }
        let report = audit(glb, Some(recipe), Some(vec![clip.clone()]), &Tolerance::default())?;
        for f in report["findings"].as_array().into_iter().flatten() {
            if !chain.is_null() && f["chain"] == chain && matches!(f["kind"].as_str(), Some("reversedAxis" | "jointLimit")) {
                chain_findings.push(f.clone());
            }
        }
    }
    let scores = [
        ("weights", region_jump / 0.35),
        ("geometry", region_aspect / (3. * mesh_aspect)),
        ("motion", if chain_findings.is_empty() { step / 45. } else { 1.5f64.max(step / 45.) }),
    ];
    let likely = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
    let control = match likely {
        "weights" => json!({"path":"skin.paint","bone":base_name(&bone),
            "edit":{"op":"smooth","bone":base_name(&bone),"iterations":40,"strength":1.0,"region":{"within":0.9}},
            "note":"Start from this smoothing stroke; narrow region.within (bone lengths) if neighbouring limbs change."}),
        "motion" => json!({"path":format!("motion.clips.{clip}"),"bone":bone,
            "note":"Revise the ops or bone tracks that write this bone, or its limits under the limb's bendLimits. If the pose is meant, motion mend works out a shape for its skin.",
            "mend":format!("motion mend RECIPE --clip {clip} --bone {bone} --out DIR")}),
        _ => json!({"path":"parts / sculpt","restCenter":center,
            "note":"Rebuild the surface near the region: the owning part's shape controls, or a sculpt stroke."}),
    };
    // Crops: one camera on the region at the worst pose, outside the limb.
    let posed_center = {
        let cs: Vec<V3> = region.iter().map(|&i| centroid(&posed_worst, &lod.tris[i])).collect();
        scale(cs.iter().fold([0.; 3], |a, &p| add(a, p)), 1. / cs.len() as f64)
    };
    let cam = if let Some(c) = like.map(|l| &l["camera"]) {
        Camera {
            eye: serde_json::from_value(c["eye"].clone())?,
            target: serde_json::from_value(c["target"].clone())?,
            fov_deg: c["fov"].as_f64().unwrap_or(30.),
            near: c["near"].as_f64().unwrap_or(0.01),
            far: c["far"].as_f64().unwrap_or(100.),
        }
    } else {
        let side = if posed_center[0] < 0. { -1. } else { 1. };
        let r = (radius * 3.).max(0.03);
        let d = r / (15f64.to_radians()).sin();
        Camera { eye: add(posed_center, scale(norm([side, 0.35, 0.45]), d)), target: posed_center, fov_deg: 30., near: d * 0.05, far: d * 20. }
    };
    let opts = Options { width: 320, height: 240, ground: false, ..Default::default() };
    let heat = |s: &[f64]| {
        let mut v = vec![1f64; lod.rest.len()];
        for (i, t) in lod.tris.iter().enumerate() {
            for &k in t {
                v[k] = v[k].max(s[i]);
            }
        }
        v
    };
    let in_region: Vec<bool> = {
        let mut m = vec![false; lod.rest.len()];
        for &i in &region {
            for &k in &lod.tris[i] {
                m[k] = true;
            }
        }
        m
    };
    let clay = [0.62f32, 0.6, 0.56];
    let mut tiles = vec![];
    let rest_scene = colored(glb, lod_index, None, 0., |v| if in_region[v] { [0.85, 0.35, 0.6] } else { clay })?;
    // The same view, moved with the region from its posed to its rest place.
    let shift = sub(center, posed_center);
    let rest_cam = Camera { eye: add(cam.eye, shift), target: add(cam.target, shift), ..cam };
    tiles.push(("rest, region".to_owned(), render(&rest_scene.meshes, &rest_cam, &opts)));
    let weight_scene = colored(glb, lod_index, Some(&clip), times[worst_i], |v| heat_ramp(lod.weight(v, &bone) as f32))?;
    tiles.push((format!("{bone} weight"), render(&weight_scene.meshes, &cam, &opts)));
    // The bone's path over every key of the clip, drawn on the stretch crops.
    let path: Vec<V3> = times.iter().map(|&t| glb.joint_transforms(Some(&clip), t).map(|j| j.iter().find(|x| x.name == bone).map(|x| x.position).unwrap_or([0.; 3]))).collect::<Result<_>>()?;
    let mut measured = vec![];
    for (label, ti, value) in [("prev", prev, s_prev), ("worst", worst_i, s_worst), ("next", next, s_next)] {
        let s = if ti == worst_i { scales_worst.clone() } else { flat(&glb.scene(lod_index, Some(&clip), times[ti], false)?).0.pipe(|p| lod.scales(&p)) };
        let h = heat(&s);
        let sc = colored(glb, lod_index, Some(&clip), times[ti], |v| heat_ramp(((h[v] - 1.) / 1.5).clamp(0., 1.) as f32))?;
        let mut img = render(&sc.meshes, &cam, &opts);
        polyline(&mut img, &cam, &path, [40, 40, 220]);
        dot_at(&mut img, &cam, path[ti], 3, [250, 250, 250]);
        img.text(6, 226, &format!("p95 {value:.3}"), 1, [20, 20, 20]);
        tiles.push((format!("{label} t={:.3}s", times[ti]), img));
        measured.push(json!({"sample":label,"time":round_dp(times[ti], 4),"regionP95Stretch":round_dp(value, 4)}));
    }
    let mut files = vec![];
    let stems: Vec<_> = tiles.iter().enumerate().map(|(k, (label, _))|
        format!("crop-{k}-{}", label.split([' ', ',']).next().unwrap_or("crop"))).collect();
    let leaves = crate::portable_name::names(&stems, ".png", 255);
    for ((_, img), leaf) in tiles.iter().zip(leaves) {
        let f = out.join(leaf);
        img.save(&f)?;
        files.push(f);
    }
    let sheet = out.join("diagnosis.png");
    contact_sheet(&tiles, 5, Some("Pink = region at rest   Weight: blue 0 .. red 1   Stretch: blue 1.0 .. red 2.5   Blue line = bone path"))?.save(&sheet)?;
    let mut report = json!({
        "clip": clip, "lod": lod_index, "lodName": lod_name, "bone": bone, "chain": chain,
        "worstTime": round_dp(times[worst_i], 4), "units": {"time":"s","length":"m"},
        "interval": {"from": round_dp(times[a], 4), "to": round_dp(times[b], 4), "threshold": round_dp(threshold, 4),
            "perKey": times.iter().zip(&per_key).map(|(t, s)| json!([round_dp(*t, 4), round_dp(*s, 4)])).collect::<Vec<_>>()},
        "samples": measured,
        "region": {"restCenter": center.map(|x| round_dp(x, 5)), "restRadius": round_dp(radius, 5), "triangles": region.len(),
            "posedCenter": posed_center.map(|x| round_dp(x, 5)), "weights": mix.iter().take(5).map(|(n, w)| json!([n, round_dp(*w, 3)])).collect::<Vec<_>>()},
        "indicators": {
            "weights": {"regionEdgeJump": round_dp(region_jump, 4), "boneEdgeJump": round_dp(bone_jump, 4), "score": round_dp(scores[0].1, 3)},
            "geometry": {"regionAspect": round_dp(region_aspect, 3), "meshAspect": round_dp(mesh_aspect, 3), "score": round_dp(scores[1].1, 3)},
            "motion": {"fromRestDeg": round_dp(from_rest, 2), "maxStepDeg": round_dp(step, 2), "chainFindings": chain_findings, "score": round_dp(scores[2].1, 3)}},
        "likely": likely,
        "control": control,
        "camera": {"eye": cam.eye, "target": cam.target, "fov": cam.fov_deg, "near": cam.near, "far": cam.far},
        "crops": files, "sheet": sheet,
    });
    if let Some(l) = like {
        let before: Vec<f64> = l["samples"].as_array().into_iter().flatten().filter_map(|s| s["regionP95Stretch"].as_f64()).collect();
        let after: Vec<f64> = report["samples"].as_array().unwrap().iter().filter_map(|s| s["regionP95Stretch"].as_f64()).collect();
        // Key times follow the bake; a rebuild with other weights can move
        // contacts and so the keys slightly. Report the largest shift.
        let times_of = |v: &Value| -> Vec<f64> { v["samples"].as_array().into_iter().flatten().filter_map(|s| s["time"].as_f64()).collect() };
        let shift = times_of(l).iter().zip(times_of(&report)).map(|(a, b)| (a - b).abs()).fold(0., f64::max);
        report["comparison"] = json!({"before": before, "after": after,
            "change": before.iter().zip(&after).map(|(b, a)| round_dp(a - b, 4)).collect::<Vec<_>>(),
            "maxTimeShift": round_dp(shift, 5), "sameRegion": true, "sameCamera": true});
    }
    gb_core::file_access::write(out.join("diagnosis.json"), serde_json::to_vec_pretty(&report)?)?;
    Ok(report)
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}
