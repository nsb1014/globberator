//! Local distortion of actual animation keys, independent of clipping and
//! joint sweeps. Keep one patch per kind per clip so a single crease crossing
//! many bones or persisting for an entire stride doesn't flood the report.
use crate::deformations::Rules;
use gb_core::math::*;
use gb_motion::{posed_skin, Clip};
use gb_rig::Asset;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

const MIN_FACES: usize = 4;
const MIN_SHARE: f64 = 0.00005;
const COMPRESSION: f64 = 0.5;
const STRETCH: f64 = 1.7;
const WARN_COMPRESSION: f64 = 0.3;
const WARN_STRETCH: f64 = 2.5;

#[derive(Clone, Copy)]
enum Kind {
    Compression,
    Stretch,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Compression => "compression",
            Self::Stretch => "stretch",
        }
    }
    fn warning(self, ratio: f64) -> bool {
        match self {
            Self::Compression => ratio <= WARN_COMPRESSION,
            Self::Stretch => ratio >= WARN_STRETCH,
        }
    }
}

pub(crate) struct Finding {
    pub flag: Value,
    // Dense triangle indices, consumed directly by inspect, never serialized.
    pub faces: Vec<usize>,
}

fn point(pos: &[f32], v: u32) -> V3 {
    let i = 3 * v as usize;
    [pos[i] as f64, pos[i + 1] as f64, pos[i + 2] as f64]
}

fn triangle(idx: &[u32], face: usize) -> [u32; 3] {
    [idx[3 * face], idx[3 * face + 1], idx[3 * face + 2]]
}

// Inverse of the Gram matrix of the two edge vectors at rest, plus the
// reciprocal squared parallelogram area. This makes each key a linear scan.
struct Rest {
    face: usize,
    inv: [f64; 3],
    det_inv: f64,
    area: f64,
}

fn rest_faces(pos: &[f32], idx: &[u32]) -> Vec<Rest> {
    (0..idx.len() / 3)
        .filter_map(|face| {
            let [a, b, c] = triangle(idx, face).map(|v| point(pos, v));
            let (u, v) = (sub(b, a), sub(c, a));
            let det = len(cross(u, v));
            let (uu, vv) = (dot(u, u), dot(v, v));
            let w = sub(b, c);
            // Very thin rest slivers amplify tiny skinning/rounding errors.
            if det <= 0.015 * uu.max(vv).max(dot(w, w)) {
                return None;
            }
            let det_inv = 1. / (det * det);
            Some(Rest {
                face,
                inv: [vv * det_inv, -2. * dot(u, v) * det_inv, uu * det_inv],
                det_inv,
                area: det * 0.5,
            })
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Hit {
    face: usize,
    ratio: f64,
    area: f64,
}

fn hits(rest: &[Rest], pos: &[f32], idx: &[u32], compression: f64, stretch: f64) -> [Vec<Hit>; 2] {
    let mut found = [vec![], vec![]];
    for r in rest {
        let (det, trace) = posed_gram(r, pos, idx);
        let hit = |ratio| Hit {
            face: r.face,
            area: r.area,
            ratio,
        };
        if det < compression * compression {
            found[0].push(hit(det.sqrt()));
        }
        if trace > stretch * stretch {
            let largest = 0.5 * (trace + (trace * trace - 4. * det).max(0.).sqrt());
            if largest > stretch * stretch {
                found[1].push(hit(largest.sqrt()));
            }
        }
    }
    found
}


/// Determinant and trace of G_rest^-1 G_posed. Its eigenvalues are
/// the squared principal length ratios; the determinant is the square
/// of the posed/rest area ratio. Shared by the legacy patch detector
/// and the per-face picture.
fn posed_gram(r: &Rest, pos: &[f32], idx: &[u32]) -> (f64, f64) {
    let [a, b, c] = triangle(idx, r.face).map(|v| point(pos, v));
    let (u, v) = (sub(b, a), sub(c, a));
    let n = cross(u, v);
    let det = dot(n, n) * r.det_inv;
    let trace = r.inv[0] * dot(u, u) + r.inv[1] * dot(u, v) + r.inv[2] * dot(v, v);
    (det, trace)
}

/// Smallest and largest *directional* length ratios, not just area.
/// Use the determinant for the smaller eigenvalue rather than subtract
/// two almost equal values. Rank loss (including a collapsed triangle)
/// is a measured zero, distinct from a degenerate rest face.
fn principal_ratios(r: &Rest, pos: &[f32], idx: &[u32]) -> Option<(f64, f64)> {
    let (det, trace) = posed_gram(r, pos, idx);
    if !det.is_finite() || !trace.is_finite() || det < 0. || trace < 0. {
        return None;
    }
    if trace == 0. {
        return (det == 0.).then_some((0., 0.));
    }
    // Scale first to avoid squaring an unnecessarily large trace.
    let largest = 0.5 * trace * (1. + (1. - 4. * (det / trace / trace)).max(0.).sqrt());
    if !largest.is_finite() || largest <= 0. {
        return None;
    }
    let smallest = (det / largest).min(largest);
    let (lo, hi) = (smallest.sqrt(), largest.sqrt());
    (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
}

/// A prepared rest scene is reused for every sampled moment. Faces remain in
/// the selected render scene's own index order, including GLB LOD primitives.
pub(crate) struct ShowRest {
    faces: Vec<Vec<Rest>>,
}

const DISPLAY_RATIO_FLOOR: f64 = 1.0 / 4_294_967_296.0;

fn check_mesh(mesh: &gb_render::RenderMesh) -> anyhow::Result<()> {
    anyhow::ensure!(mesh.positions.len() % 3 == 0 && mesh.indices.len() % 3 == 0,
        "stretch picture needs indexed triangle meshes");
    anyhow::ensure!(mesh.indices.iter().all(|&i| (i as usize) < mesh.positions.len() / 3),
        "stretch picture mesh index outside positions");
    Ok(())
}

impl ShowRest {
    pub(crate) fn new(rest: &gb_render::Scene) -> anyhow::Result<Self> {
        let mut faces = Vec::with_capacity(rest.meshes.len());
        for mesh in &rest.meshes {
            check_mesh(mesh)?;
            // The legacy rest sliver exclusion is retained; non-finite
            // Gram data is unmeasured as well, not a neutral strain value.
            let mut f = rest_faces(&mesh.positions, &mesh.indices);
            f.retain(|r| r.area.is_finite() && r.area > 0.
                && r.det_inv.is_finite() && r.inv.iter().all(|v| v.is_finite()));
            faces.push(f);
        }
        Ok(Self { faces })
    }

    pub(crate) fn measure(&self, rest: &gb_render::Scene, posed: &gb_render::Scene)
        -> anyhow::Result<crate::show::Measurement>
    {
        anyhow::ensure!(self.faces.len() == rest.meshes.len(), "stretch rest scene changed");
        // Index order is stable for two renders of the same Source+LOD.
        // A mesh count mismatch makes all correspondence ambiguous.
        let same_count = rest.meshes.len() == posed.meshes.len();
        let mut values = Vec::with_capacity(posed.meshes.len());
        let (mut measured, mut total, mut skipped_rest, mut skipped_pose) = (0usize, 0usize, 0usize, 0usize);
        let (mut floor_faces, mut zero_faces, mut clamped_faces) = (0usize, 0usize, 0usize);
        let mut lo_all: Option<f64> = None;
        let mut hi_all: Option<f64> = None;
        let mut peak: Option<(usize, usize)> = None;
        let mut peak_ratios = None;
        let mut priority = 0_f64;
        let mut mismatched = vec![];
        for (mi, mesh) in posed.meshes.iter().enumerate() {
            check_mesh(mesh)?;
            let n = mesh.indices.len() / 3;
            total += n;
            let mut row = vec![None; n];
            if same_count && rest.meshes[mi].indices == mesh.indices
                && rest.meshes[mi].positions.len() == mesh.positions.len()
            {
                let faces = &self.faces[mi];
                skipped_rest += n - faces.len();
                for r in faces {
                    let Some((lo, hi)) = principal_ratios(r, &mesh.positions, &mesh.indices) else {
                        skipped_pose += 1;
                        continue;
                    };
                    measured += 1;
                    lo_all = Some(lo_all.map_or(lo, |v| v.min(lo)));
                    hi_all = Some(hi_all.map_or(hi, |v| v.max(hi)));
                    zero_faces += (lo == 0.) as usize;
                    floor_faces += (lo < DISPLAY_RATIO_FLOOR) as usize;
                    let a = lo.log2();
                    let b = hi.log2();
                    // Reciprocal length ratios have equal and opposite
                    // color values. An area-preserving 2x/0.5x deformation
                    // therefore remains visible. Keep both raw extrema in
                    // the reply, even when only one color fits the face.
                    let actual = if b.abs() >= a.abs() { b } else { a };
                    // Zero compression has infinite log magnitude. It
                    // outranks a finite change, but the picture saturates
                    // below the reported ratio floor and stays finite.
                    let value = actual.max(DISPLAY_RATIO_FLOOR.log2());
                    clamped_faces += (actual < value) as usize;
                    let score = if actual.is_finite() { actual.abs() } else { f64::MAX };
                    row[r.face] = Some(value);
                    if score > priority {
                        priority = score;
                        peak = Some((mi, r.face));
                        peak_ratios = Some((lo, hi, value));
                    }
                }
            } else {
                mismatched.push(mi);
            }
            values.push(row);
        }
        let summary = json!({
            "metric":"log2 of the principal length ratio farthest from one",
            "minimumPrincipalRatio":lo_all,"maximumPrincipalRatio":hi_all,
            "measuredFaces":measured,"totalFaces":total,"unmeasuredFaces":total-measured,
            "unmeasuredRestSliverOrGramFaces":skipped_rest,
            "unmeasuredPosedGramFaces":skipped_pose,
            "meshCountMismatch":!same_count,"unmatchedMeshIndices":mismatched,
            "zeroPrincipalRatioFaces":zero_faces,
            "displayRatioFloor":DISPLAY_RATIO_FLOOR,
            "facesBelowDisplayRatioFloor":floor_faces,
            "displayClampedFaces":clamped_faces,
            "peakRatios":peak_ratios.map(|(lo,hi,value)|json!({
                "minimumPrincipalRatio":lo,"maximumPrincipalRatio":hi,"log2Ratio":value
            }))
        });
        Ok(crate::show::Measurement { values, priority, peak, summary, units:"log2 ratio".into(), cover:None })
    }
}

struct Peak {
    warning: bool,
    score: f64,
    ratio: f64,
    share: f64,
    frame: usize,
    anchor: u32,
    at: V3,
    faces: Vec<usize>,
}

fn edges([a, b, c]: [u32; 3]) -> [(u32, u32); 3] {
    [(a, b), (b, c), (c, a)].map(|(i, j)| (i.min(j), i.max(j)))
}

fn observe(
    mut emit: impl FnMut(Peak),
    kind: Kind,
    frame: usize,
    hits: &[Hit],
    total: f64,
    pos: &[f32],
    idx: &[u32],
) {
    if hits.len() < MIN_FACES {
        return;
    }
    // Flood only the sparse set of affected faces. Vertex-only contacts and
    // disconnected components may not pool their area to qualify.
    let mut by_edge = HashMap::new();
    let mut adjacent = vec![vec![]; hits.len()];
    for (i, h) in hits.iter().enumerate() {
        for edge in edges(triangle(idx, h.face)) {
            if let Some(j) = by_edge.insert(edge, i) {
                adjacent[i].push(j);
                adjacent[j].push(i);
            }
        }
    }
    let mut seen = vec![false; hits.len()];
    let mut stack = Vec::new();
    let mut patch = Vec::new();
    for start in 0..hits.len() {
        if seen[start] {
            continue;
        }
        stack.push(start);
        patch.clear();
        let mut area = 0.;
        while let Some(i) = stack.pop() {
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            patch.push(hits[i]);
            area += hits[i].area;
            stack.extend(adjacent[i].iter().copied());
        }
        let share = area / total;
        if patch.len() < MIN_FACES || share < MIN_SHARE {
            continue;
        }
        // An area-weighted median resists outliers and local over-tessellation.
        patch.sort_unstable_by(|a, b| a.ratio.total_cmp(&b.ratio).then(a.face.cmp(&b.face)));
        let mut mass = 0.;
        let mut ratio = patch[0].ratio;
        for h in &patch {
            mass += h.area;
            ratio = h.ratio;
            if mass >= area / 2. {
                break;
            }
        }
        let warning = kind.warning(ratio);
        let score = (1. - ratio).abs() * share.sqrt();
        // Mark a real vertex near the patch centroid, even on a curved limb.
        let mut sum = [0.; 3];
        for h in &patch {
            for v in triangle(idx, h.face) {
                sum = add(sum, scale(point(pos, v), h.area));
            }
        }
        let center = scale(sum, 1. / (3. * area));
        let anchor = patch
            .iter()
            .flat_map(|h| triangle(idx, h.face))
            .min_by(|&a, &b| {
                len(sub(point(pos, a), center)).total_cmp(&len(sub(point(pos, b), center)))
            })
            .unwrap();
        emit(Peak {
            warning,
            score,
            ratio,
            share,
            frame,
            anchor,
            at: point(pos, anchor),
            faces: patch.iter().map(|h| h.face).collect(),
        });
    }
}

pub(crate) fn find(asset: &Asset, clips: &[Clip], rules: &Rules) -> Vec<Finding> {
    let mut out = vec![];
    if clips.is_empty() {
        return out;
    }
    let rest = rest_faces(&asset.positions, &asset.indices);
    let total = rest.iter().map(|f| f.area).sum();
    let owner = crate::diag::dominant_bone(asset);
    let kinds = [Kind::Compression, Kind::Stretch];
    for clip in clips {
        // Keep unmatched findings independently. A large accepted patch
        // must not hide a different patch or a smaller limit violation.
        let mut best: BTreeMap<(usize, Option<usize>), Peak> = BTreeMap::new();
        // Preserve default diagnostics and test stricter limits separately:
        // changing one region must not grow/merge ordinary warning patches.
        let mut thresholds = vec![(COMPRESSION, STRETCH, None)];
        for limit in rules.stricter(&clip.name, "compression", 1. - COMPRESSION) {
            thresholds.push((1. - limit, f64::INFINITY, Some(limit)));
        }
        for limit in rules.stricter(&clip.name, "stretch", STRETCH) {
            thresholds.push((0., limit, Some(limit)));
        }
        for (frame, &time) in clip.times.iter().enumerate() {
            let (positions, _) = posed_skin(asset, Some(clip), time as f64);
            for &(compression, stretch, strict) in &thresholds {
                let affected = hits(&rest, &positions, &asset.indices, compression, stretch);
                for i in 0..2 {
                    observe(
                        |p| {
                            let bone = &asset.bones[owner[p.anchor as usize]].name;
                            let rule = rules.matching(
                                &clip.name,
                                bone,
                                kinds[i].name(),
                                point(&asset.positions, p.anchor),
                            );
                            if strict.is_some() && rule.map(|k| rules.limit(k)) != strict {
                                return;
                            }
                            let key = (i, rule);
                            if let Some(b) = best.get(&key) {
                                if rule.is_some() {
                                    if (1. - b.ratio).abs() >= (1. - p.ratio).abs() {
                                        return;
                                    }
                                } else if (b.warning, b.score) >= (p.warning, p.score) {
                                    return;
                                }
                            }
                            best.insert(key, p);
                        },
                        kinds[i],
                        frame,
                        &affected[i],
                        total,
                        &positions,
                        &asset.indices,
                    );
                }
            }
        }
        for ((i, rule), p) in best {
            let kind = kinds[i];
            let t = clip.times[p.frame] as f64;
            let bone = &asset.bones[owner[p.anchor as usize]].name;
            let metric = match kind {
                Kind::Compression => "areaRatio",
                Kind::Stretch => "stretchRatio",
            };
            let mut flag = json!({
                "source":"deformation","kind":kind.name(),"severity":if p.warning {"warning"} else {"info"},
                "clip":clip.name,"bone":bone,"frame":p.frame,"peakTime":t,"from":t,"to":t,
                "anchorVertex":p.anchor,"at":p.at,"restAt":point(&asset.positions,p.anchor),
                "triangles":p.faces.len(),"restAreaShare":p.share,
                "look":format!("{} at {t:.4}s: {bone} {}, {metric} {:.3} over {} triangles",clip.name,kind.name(),p.ratio,p.faces.len())
            });
            flag[metric] = json!(p.ratio);
            if let Some(index) = rule {
                rules.mark(
                    &mut flag,
                    index,
                    match kind {
                        Kind::Compression => 1. - p.ratio,
                        Kind::Stretch => p.ratio,
                    },
                );
            }
            out.push(Finding {
                flag,
                faces: p.faces,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_motion::{Channel, Track};

    #[test]
    fn principal_stretch_catches_area_preserving_distortion_but_ignores_rigid_motion() {
        let idx = [0, 1, 2];
        let rest = rest_faces(&[0., 0., 0., 1., 0., 0., 1., 1., 0.], &idx);
        let rigid = [3., 2., 0., 3., 2., 1., 3., 3., 1.];
        assert!(hits(&rest, &rigid, &idx, COMPRESSION, STRETCH)
            .iter()
            .all(Vec::is_empty));
        let posed = [0., 0., 0., 2., 0., 0., 2., 0.5, 0.];
        let [compressed, stretched] = hits(&rest, &posed, &idx, COMPRESSION, STRETCH);
        assert!(compressed.is_empty());
        assert!((stretched[0].ratio - 2.).abs() < 1e-6);
    }


    fn scene(pos: &[f32], idx: &[u32]) -> gb_render::Scene {
        gb_render::Scene { meshes: vec![gb_render::RenderMesh {
            positions: pos.to_vec(), indices: idx.to_vec(), ..Default::default()
        }], joints: vec![] }
    }

    #[test]
    fn picture_measures_both_principal_ratios_and_reuses_rest() {
        let idx = [0, 1, 2];
        let r = scene(&[0., 0., 0., 1., 0., 0., 1., 1., 0.], &idx);
        let rest = ShowRest::new(&r).unwrap();
        let rigid = scene(&[3., 2., 0., 3., 2., 1., 3., 3., 1.], &idx);
        let measured = rest.measure(&r, &rigid).unwrap();
        assert!(measured.values[0][0].unwrap().abs() < 1e-9);
        assert_eq!(measured.summary["measuredFaces"], 1);
        assert_eq!(measured.summary["unmeasuredFaces"], 0);
        let stretch = scene(&[0., 0., 0., 2., 0., 0., 2., 0.5, 0.], &idx);
        let measured = rest.measure(&r, &stretch).unwrap();
        assert!((measured.values[0][0].unwrap().abs() - 1.).abs() < 1e-9);
        assert_eq!(measured.peak, Some((0, 0)));
        assert!((measured.summary["minimumPrincipalRatio"].as_f64().unwrap() - 0.5).abs() < 1e-9);
        assert!((measured.summary["maximumPrincipalRatio"].as_f64().unwrap() - 2.).abs() < 1e-9);
        // Uniform compression is not an area ratio (0.25) or an
        // expansion. The chosen ratio is 0.5 and its log2 is -1.
        let compression = scene(&[0., 0., 0., 0.5, 0., 0., 0.5, 0.5, 0.], &idx);
        let measured = rest.measure(&r, &compression).unwrap();
        assert!((measured.values[0][0].unwrap() + 1.).abs() < 1e-9);
        assert!((measured.summary["minimumPrincipalRatio"].as_f64().unwrap() - 0.5).abs() < 1e-9);
        assert!((measured.summary["maximumPrincipalRatio"].as_f64().unwrap() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn picture_distinguishes_rank_loss_from_unmeasured_faces() {
        // First rest triangle is usable. Second is collinear; third is
        // a rest sliver (same exclusion as the legacy detector).
        let idx = [0, 1, 2, 3, 4, 5, 6, 7, 8];
        let rest_positions = [
            0.,0.,0., 1.,0.,0., 0.,1.,0.,
            2.,0.,0., 3.,0.,0., 4.,0.,0.,
            5.,0.,0., 6.,0.,0., 6.,0.001,0.
        ];
        let r = scene(&rest_positions, &idx);
        let mut pos = rest_positions;
        // Rank one posed triangle: precisely collapsed in one direction.
        pos[6..9].copy_from_slice(&[0.5, 0., 0.]);
        let p = scene(&pos, &idx);
        let rest = ShowRest::new(&r).unwrap();
        let measured = rest.measure(&r, &p).unwrap();
        assert_eq!(measured.values[0], vec![Some(-32.), None, None]);
        assert_eq!(measured.summary["measuredFaces"], 1);
        assert_eq!(measured.summary["unmeasuredRestSliverOrGramFaces"], 2);
        assert_eq!(measured.summary["minimumPrincipalRatio"], 0.);
        assert_eq!(measured.summary["zeroPrincipalRatioFaces"], 1);
        assert_eq!(measured.summary["facesBelowDisplayRatioFloor"], 1);
        assert_eq!(measured.peak, Some((0, 0)));

        let mismatch = scene(&pos, &[0, 2, 1, 3, 4, 5, 6, 7, 8]);
        let measured = rest.measure(&r, &mismatch).unwrap();
        assert_eq!(measured.values[0], vec![None, None, None]);
        assert_eq!(measured.summary["unmatchedMeshIndices"], json!([0]));
        assert_eq!(measured.summary["unmeasuredFaces"], 3);
        assert!(measured.summary["minimumPrincipalRatio"].is_null());
        assert_eq!(measured.peak, None);
    }

    #[test]
    fn isolated_or_tiny_patches_are_ignored() {
        let mut best = None;
        let hits: Vec<_> = (0..4)
            .map(|face| Hit {
                face,
                area: 1.,
                ratio: 0.1,
            })
            .collect();
        let pos = [0.; 21];
        let disconnected = [0, 1, 2, 2, 1, 3, 3, 4, 5, 5, 4, 6];
        observe(
            |p| best = Some(p),
            Kind::Compression,
            0,
            &hits,
            4.,
            &pos,
            &disconnected,
        );
        assert!(best.is_none());
        let connected = [0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5];
        observe(
            |p| best = Some(p),
            Kind::Compression,
            0,
            &hits,
            1e6,
            &pos,
            &connected,
        );
        assert!(best.is_none());
        observe(
            |p| best = Some(p),
            Kind::Compression,
            0,
            &hits,
            4.,
            &pos,
            &connected,
        );
        assert!(best.unwrap().warning);
    }

    #[test]
    fn flags_report_exact_baked_keys_and_measured_regions() {
        let recipe =
            gb_core::Recipe::from_value(crate::ops::new_recipe("pulse", "blank").unwrap()).unwrap();
        let asset = gb_rig::assemble(
            &recipe,
            &gb_rig::AssembleOptions {
                voxel: Some(0.04),
                ..Default::default()
            },
        )
        .unwrap();
        let clip = Clip {
            shapes: vec![],
            glides: vec![],
            before: None, dents: vec![], pressed: vec![], skin_anchor_triangles: vec![], settle_pressure: vec![],
            name: "pulse".into(),
            duration: 1.,
            times: vec![0., 0.137, 1.],
            tracks: vec![Track {
                bone: 0,
                channel: Channel::Scale(vec![[1.; 3], [0.4; 3], [3.; 3]]),
            }],
            report: json!({}),
        };
        let found = find(&asset, std::slice::from_ref(&clip), &Rules::empty());
        assert_eq!(found.len(), 2);
        let c = &found[0].flag;
        assert_eq!(c["kind"], "compression");
        assert_eq!(c["severity"], "warning");
        assert_eq!(c["frame"], 1);
        assert_eq!(c["peakTime"], 0.137_f32 as f64);
        assert!((c["areaRatio"].as_f64().unwrap() - 0.16).abs() < 1e-4);
        assert!(c["bone"].is_string());
        assert_ne!(c["restAt"], c["at"]);
        assert_eq!(c["triangles"], found[0].faces.len());
        assert!(c.get("pass").is_none());
        let s = &found[1].flag;
        assert_eq!(s["kind"], "stretch");
        assert_eq!(s["frame"], 2);
        assert!((s["stretchRatio"].as_f64().unwrap() - 3.).abs() < 1e-4);

        let mut scoped = recipe.clone();
        let declaration = json!({"kind":"compression","bone":c["bone"],"clip":"pulse","region":{"center":c["restAt"],"radius":0.01},"limit":0.85});
        scoped.0["expectations"]["deformations"] = json!([declaration]);
        let clips = std::slice::from_ref(&clip);
        let read = |r: &gb_core::Recipe| Rules::read(r, &asset, clips, false, 1., 1.);
        let marked = find(&asset, clips, &read(&scoped).unwrap());
        assert_eq!(marked[0].flag["severity"], "expected");
        assert_eq!(marked[1].flag["severity"], "warning");
        let summary =
            |events: &[Finding]| crate::deformations::summary(events.iter().map(|f| &f.flag));
        assert_eq!(summary(&marked)["pass"], true);
        scoped.0["expectations"]["deformations"][0]["limit"] = json!(0.8);
        let blocked = find(&asset, clips, &read(&scoped).unwrap());
        assert_eq!(blocked[0].flag["severity"], "error");
        assert_eq!(summary(&blocked)["pass"], false);
        let shallow = Clip {
            shapes: vec![],
            glides: vec![],
            before: None, dents: vec![], pressed: vec![], skin_anchor_triangles: vec![], settle_pressure: vec![],
            name: "pulse".into(),
            duration: 1.,
            times: vec![0., 1.],
            tracks: vec![Track {
                bone: 0,
                channel: Channel::Scale(vec![[1.; 3], [0.8; 3]]),
            }],
            report: json!({}),
        };
        scoped.0["expectations"]["deformations"][0]["limit"] = json!(0.30);
        let strict = find(&asset, &[shallow], &read(&scoped).unwrap());
        assert_eq!(summary(&strict)["pass"], false);
        scoped.0["expectations"]["deformations"][0]["region"]["center"] = json!([11., 12., 13.]);
        let elsewhere = find(&asset, clips, &read(&scoped).unwrap());
        assert_eq!(elsewhere[0].flag["severity"], "warning");
        for (key, value) in [
            ("kind", json!("ground")),
            ("limit", json!(1.)),
            ("kind", json!("collision")),
            ("region", json!({})),
            ("bone", json!("*")),
            ("clip", json!("not-an-action")),
        ] {
            let mut bad = scoped.clone();
            bad.0["expectations"]["deformations"][0][key] = value;
            assert!(read(&bad).is_err());
        }
    }
}
