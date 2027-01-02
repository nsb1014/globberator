use crate::layout::{layout, Layout};
use rayon::prelude::*;
use crate::skin::{skin_clay, write_influences};
use crate::{TipContacts, CLAY_TONE};
use anyhow::{ensure, Context, Result};
use gb_clay::{mesh_nested, primitive_bounds, Grid};
use gb_core::{json, math::*, Recipe};
use serde_json::{json, Value};
use std::collections::HashMap;

/// A bone at rest. Bones carry no rest rotation: frames are world-aligned.
#[derive(Clone, Debug)]
pub struct Bone { pub name: String, pub parent: Option<usize>, pub rest: V3, pub leaf: bool }

#[derive(Clone)]
pub struct Asset {
    pub name: String,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub colors: Vec<f32>,
    /// Rest-vertex roughness for direct recipe previews only; never exported.
    pub preview_roughness: Option<Vec<f32>>,
    pub indices: Vec<u32>,
    pub skin_index: Vec<u16>,
    pub skin_weight: Vec<f32>,
    pub bones: Vec<Bone>,
    pub bone_index: HashMap<String, usize>,
    pub contacts: Vec<(String, V3)>,
    pub layout: Layout,
    pub report: Value,
    pub ground: f64,
    /// Source regions (see `Layout::regions`) and each vertex's region.
    pub regions: Vec<String>,
    pub region: Vec<u32>,
    /// How far each vertex moves in each shape, at full strength.
    pub shapes: Vec<Shape>,
    /// For a clip that is posed once more: what its finished skin did, which its holds go by.
    pub felt: std::collections::BTreeMap<String, Vec<Felt>>,
    /// What the glides' extra bones hold of the skin, and which bones held it before.
    pub lent: Vec<crate::glide::Lent>,
    /// First vertex of each of the layout's direct meshes.
    pub mesh_start: Vec<usize>,
    pub cover: Vec<crate::CoverPiece>,
    /// With a sculpt stack applied: the same build without it, which the
    /// joints are fitted to and the repair checks compare against.
    pub unsculpted: Option<Box<Asset>>,
    /// With both a sculpt stack and cages: the same build before the cages.
    pub uncaged: Option<Box<Asset>>,
    /// How the cages move a place on the creature. None without any.
    pub reshape: Option<crate::cage::Reshape>,
    /// Where each vertex was before the cages, in the recipe's space. Empty without any.
    pub rests: Vec<V3>,
    /// Edges that run round joints.
    pub rings: crate::rings::Rings,
}

/// A shape that came on only after the holds of a clip were solved.
#[derive(Clone, Debug)]
pub struct Felt {
    pub shape: usize,
    /// How much further on it is than when they were, at each key.
    pub on: Vec<f32>,
    /// What presses it in: the region, a place that it touches and how deep it goes there.
    /// What presses a place isn't carried along by its dent.
    pub by: Vec<(String, V3, f64)>,
}

/// One of the recipe's `shapes` on the finished skin, in rest space.
#[derive(Clone, Debug)]
pub struct Shape { pub name: String, pub moves: Vec<[f32; 3]>, pub normals: Vec<[f32; 3]> }

/// Run a shape's ops over the skin.
fn shape_moves(shape: &crate::sculpt::Shape, positions: &[f32], normals: &[f32], indices: &[u32], ground: f64) -> Shape {
    let at = |v: &[f32], i: usize| [v[3 * i] as f64, v[3 * i + 1] as f64, v[3 * i + 2] as f64];
    let mut moves: Vec<[f32; 3]> = (0..positions.len() / 3).into_par_iter().map(|i| {
        let p = at(positions, i);
        let rest = [p[0], p[1] - ground, p[2]];
        let to = shape.ops.iter().fold(rest, |p, op| op.carry(p, rest, at(normals, i)));
        sub(to, rest).map(|x| x as f32)
    }).collect();
    if let Some(m) = &shape.moves {
        let skin: Vec<(V3, V3)> = (0..positions.len() / 3).map(|i| { let p = at(positions, i); ([p[0], p[1] - ground, p[2]], at(normals, i)) }).collect();
        for (to, by) in moves.iter_mut().zip(m.carry(&skin)) { for k in 0..3 { to[k] += by[k] as f32; } }
    }
    let normals = turned(positions, &moves, normals, indices);
    Shape { name: shape.name.clone(), moves, normals }
}

/// The normals of the surface moved by `moves`, less the ones it had.
pub fn turned(positions: &[f32], moves: &[[f32; 3]], normals: &[f32], indices: &[u32]) -> Vec<[f32; 3]> {
    let there: Vec<f32> = positions.iter().zip(moves.iter().flatten()).map(|(a, b)| a + b).collect();
    vertex_normals(&there, indices).chunks_exact(3).zip(normals.chunks_exact(3)).map(|(a, b)| [a[0] - b[0], a[1] - b[1], a[2] - b[2]]).collect()
}

impl Asset {
    pub fn bone(&self, name: &str) -> Option<&Bone> { self.bone_index.get(name).map(|&i| &self.bones[i]) }
    pub fn vertex_count(&self) -> usize { self.positions.len() / 3 }
    /// A draft has only joints and contact landmarks to frame.
    pub fn bounds(&self) -> (V3, V3) {
        if self.positions.is_empty() && self.report["draft"] == true {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in self.bones.iter().filter(|b| b.parent.is_some()).map(|b| b.rest)
                .chain(self.contacts.iter().map(|(_, p)| *p)) {
                for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); }
            }
            return (lo, hi);
        }
        bounds_of(&self.positions)
    }
}

pub fn bounds_of(p: &[f32]) -> (V3, V3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in p.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(v[k] as f64); hi[k] = hi[k].max(v[k] as f64); } }
    (lo, hi)
}

pub fn srgb_to_linear(c: f64) -> f64 { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }

/// Area-weighted vertex normals (three.js computeVertexNormals).
pub fn vertex_normals(positions: &[f32], indices: &[u32]) -> Vec<f32> {
    let mut acc = vec![0f64; positions.len()];
    let p = |i: u32| { let i = 3 * i as usize; [positions[i] as f64, positions[i + 1] as f64, positions[i + 2] as f64] };
    for t in indices.chunks_exact(3) {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let n = cross(sub(c, b), sub(a, b));
        for &i in t { for k in 0..3 { acc[3 * i as usize + k] += n[k]; } }
    }
    acc.chunks_exact(3).flat_map(|n| { let u = norm([n[0], n[1], n[2]]); [u[0] as f32, u[1] as f32, u[2] as f32] }).collect()
}

/// A named independent clay shell that produced no surface at the sampled
/// resolution. Kept distinct from malformed input, missing shapes and every
/// other build failure so an ordinary coarse preview can retry once.
#[derive(Debug)]
pub struct EmptyIndependentSurface {
    pub name: String,
    pub voxel: f64,
    pub finest_voxel: f64,
}

impl std::fmt::Display for EmptyIndependentSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "independent surface {} has no triangles at voxel {} (finest sampled voxel {}); check its shapes or decrease the voxel size with clay.detail or --voxel. Thin clay needs roughly two or more cells across its thickness",
            self.name, self.voxel, self.finest_voxel)
    }
}
impl std::error::Error for EmptyIndependentSurface {}

#[derive(Clone, Debug, Default)]
pub struct AssembleOptions { pub voxel: Option<f64>, pub smoothing: Option<usize>, pub falloff: Option<f64>, pub sculpt: SculptMode,
    /// Leave the cages out.
    pub uncaged: bool }

/// How the sculpt stack is applied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SculptMode {
    /// Each operation visits its own box.
    #[default]
    Bounded,
    /// Every operation visits every cell: the slow reference.
    Dense,
    /// No operation runs, as if every one were disabled.
    Off,
}

/// Joint indices in the placed tip's subtree, in skin order.
/// The arm/leg terminal is deliberately not part of the tip subtree.
pub fn tip_bones(limb: &crate::LimbEntry, bones: &[Bone], index: &HashMap<String, usize>) -> Vec<usize> {
    let Some(root) = limb.tip_bone.as_ref().and_then(|n| index.get(n)).copied() else { return vec![] };
    let mut indices = vec![root];
    for (i, bone) in bones.iter().enumerate().skip(root + 1) {
        if bone.parent.is_some_and(|p| indices.contains(&p)) { indices.push(i); }
    }
    indices
}

/// Shared selection for dense contact fitting and LOD surface diagnostics.
/// Anatomical tips can be built directly on the terminal bone without a tip
/// subtree. Its weighted skin is then a proxy (which may also include ankle
/// skin), not an independently fitted sole. TipMesh never falls back.
pub fn contact_diagnostic_bones(limb: &crate::LimbEntry, bones: &[Bone], index: &HashMap<String, usize>) -> (Vec<usize>, &'static str) {
    let terminal = || limb.bones.last().and_then(|b| index.get(b)).copied().into_iter().collect();
    match limb.tip_contacts {
        TipContacts::TerminalMesh => (terminal(), "terminal"),
        TipContacts::Anatomical if limb.tip_bone.is_none() => (terminal(), "terminalHostProxy"),
        _ => (tip_bones(limb, bones, index), "tipSubtree"),
    }
}

/// The same dominance rule before and after LOD simplification: a single
/// selected bone must carry more than half the vertex's weight.
pub fn contact_diagnostic_vertices(skin_index: &[u16], skin_weight: &[f32], selected: &[usize]) -> Vec<usize> {
    skin_index.chunks_exact(4).zip(skin_weight.chunks_exact(4)).enumerate()
        .filter_map(|(v, (indices, weights))| {
            let mut best = 0;
            for k in 1..4 { if weights[k] > weights[best] { best = k; } }
            (weights[best] > 0.5 && selected.contains(&(indices[best] as usize))).then_some(v)
        }).collect()
}

/// The pivot, across the bone, about which a joint's skin keeps its volume
/// to first order when the joint bends or side-bends.
///
/// Turning the bones a joint moves by a small angle θ about axis u through c
/// displaces each skinned point by W·θ·u×(p−c), W the weight of those bones.
/// The volume changes by θ·u·∫(p−c)×∇W dV = θ·u·(M − c×F), with, by the
/// divergence theorem on the closed surface, M = ∮W·p×n dS and F = ∮W·n dS.
/// Requiring zero for the bend and side axes (both across the bone `a`)
/// gives two linear equations for c across the bone; along it c stays at
/// `head`. Returns None when the weights hold nothing to solve for.
pub fn volume_pivot(positions: &[f32], indices: &[u32], w: &[f64], head: V3, a: V3) -> Option<V3> {
    let at = |v: u32| { let v = 3 * v as usize; [positions[v] as f64, positions[v + 1] as f64, positions[v + 2] as f64] };
    let (mut m, mut f) = ([0.0; 3], [0.0; 3]);
    for t in indices.chunks_exact(3) {
        let wt = (w[t[0] as usize] + w[t[1] as usize] + w[t[2] as usize]) / 3.0;
        if wt <= 0.0 { continue; }
        let (p0, p1, p2) = (at(t[0]), at(t[1]), at(t[2]));
        let n2 = cross(sub(p1, p0), sub(p2, p0)); // 2·area·n
        let c = sub(scale(add(add(p0, p1), p2), 1.0 / 3.0), head);
        m = add(m, scale(cross(c, n2), 0.5 * wt));
        f = add(f, scale(n2, 0.5 * wt));
    }
    let a = norm(a);
    let reference = if dot(a, [0.0, 1.0, 0.0]).abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let e1 = norm(cross(a, reference));
    let e2 = cross(a, e1);
    // c = head + x·e1 + y·e2: (x·e1 + y·e2)·(F×u) = M·u for u = e1, e2.
    let (r1, r2) = (cross(f, e1), cross(f, e2));
    let (a11, a12, b1) = (dot(e1, r1), dot(e2, r1), dot(m, e1));
    let (a21, a22, b2) = (dot(e1, r2), dot(e2, r2), dot(m, e2));
    let det = a11 * a22 - a12 * a21;
    let scale_f = dot(f, f).sqrt();
    if det.abs() <= 1e-9 * scale_f * scale_f || scale_f <= 0.0 { return None; }
    let x = (b1 * a22 - a12 * b2) / det;
    let y = (a11 * b2 - a21 * b1) / det;
    Some(add(head, add(scale(e1, x), scale(e2, y))))
}

/// Centre each appendage's root pivot in the skin it bends.
///
/// Linear blend skinning changes a joint's volume in proportion to the bend
/// angle when the pivot sits off the centre of the skin its weights bend:
/// one side of the root swells and the other collapses (a shoulder set on
/// the chest wall bulges the chest when the leg swings). So, as a rigger
/// would, move the root bone's head across the bone (never along it) to the
/// pivot that keeps the volume to first order (`volume_pivot`). The clay and
/// the weights stay as built; only the point the appendage turns about
/// moves, and never by more than the root's own reach. `"pivot": "mount"` on
/// a limb or part keeps the authored joint. Returns what moved.
use gb_core::field_fact::{FieldFact,FieldGroup};
const PIVOTS: &[FieldFact] = &[FieldFact::with_example("NAME","Exact resolved nonroot bone name. Absolute [x,y,z] before grounding, in recipe units; finite exported f32 position.", "[0,0.2,0.1]")];
pub(crate) fn field_groups() -> Vec<FieldGroup> { vec![FieldGroup::new("rig.pivots",PIVOTS)] }
fn centre_pivots(recipe: &Recipe, lay: &Layout, bones: &mut [Bone], positions: &[f32], indices: &[u32], skin_index: &[u16], skin_weight: &[f32]) -> Vec<Value> {
    let keep: Vec<&str> = recipe.limbs().iter().chain(recipe.parts().iter())
        .filter(|x| json::s(x, "pivot") == Some("mount")).filter_map(|x| json::s(x, "uid")).collect();
    let n = positions.len() / 3;
    let mut out = vec![];
    for ((join, name), owner) in lay.joins.iter().zip(&lay.join_bones).zip(&lay.join_owners) {
        if keep.contains(&owner.as_str()) { continue; }
        // Authored joints keep the pivot they were given.
        if lay.skeleton.contains(name) { continue; }
        let Some(b) = bones.iter().position(|x| &x.name == name) else { continue };
        let mut moved = vec![false; bones.len()];
        for i in 0..bones.len() {
            let mut c = Some(i);
            while let Some(k) = c { if k == b { moved[i] = true; break; } c = bones[k].parent; }
        }
        let w: Vec<f64> = (0..n).map(|v| (0..4).filter(|&k| moved[skin_index[4 * v + k] as usize]).map(|k| skin_weight[4 * v + k] as f64).sum()).collect();
        let head = bones[b].rest;
        let Some(c) = volume_pivot(positions, indices, &w, head, join.axis) else { continue };
        let shift = sub(c, head);
        // The pivot may move only within the skin the joint bends: the
        // radius of its blend zone across the bone (and never past the root).
        let (mut sw, mut r2) = (0.0, 0.0);
        for v in 0..n {
            let z = 4.0 * w[v] * (1.0 - w[v]);
            if z <= 0.0 { continue; }
            let d = sub([positions[3 * v] as f64, positions[3 * v + 1] as f64, positions[3 * v + 2] as f64], head);
            let d = sub(d, scale(join.axis, dot(d, join.axis)));
            sw += z;
            r2 += z * dot(d, d);
        }
        let zone = if sw > 0.0 { (r2 / sw).sqrt() } else { 0.0 };
        let limit = zone.min(join.reach.max(join.k));
        if len(shift) > limit {
            out.push(serde_json::json!({"bone": name, "shift": 0.0, "kept": "the volume-keeping pivot lies outside the skin the joint bends", "wanted": round_dp(len(shift), 4), "limit": round_dp(limit, 4)}));
            continue;
        }
        bones[b].rest = c;
        out.push(serde_json::json!({"bone": name, "shift": round_dp(len(shift), 4), "from": head.map(|x| round_dp(x, 4)), "to": c.map(|x| round_dp(x, 4))}));
    }
    out
}

fn index_bones(lay: &Layout) -> HashMap<String, usize> {
    lay.bones.iter().enumerate().map(|(i, b)| (b.name.clone(), i)).collect()
}

/// Both paths use the same hierarchy, ground translation and override order.
/// Only assembled clay provides a surface for automatic pivot centering.
fn skeleton(
    recipe: &Recipe, lay: &Layout, bone_index: &HashMap<String, usize>, ground: f64,
    auto_pivots: impl FnOnce(&mut [Bone]) -> Vec<Value>,
) -> Result<(Vec<Bone>, Vec<Value>, Vec<(String, V3)>)> {
    let lift = |p: V3| [p[0], p[1] + ground, p[2]];

    let mut bones: Vec<Bone> = lay.bones.iter().map(|b| Bone {
        name: b.name.clone(), parent: b.parent.as_ref().map(|p| bone_index[p]),
        // The root is the ground origin.
        rest: if b.parent.is_none() { [0.0; 3] } else { lift(b.position) }, leaf: b.leaf,
    }).collect();
    let mut pivots = auto_pivots(&mut bones);
    // Publish exact ungrounded recipe coordinates beside the legacy rounded
    // display values. Sculpted builds may reuse an unsculpted pivot report:
    // those recipe coordinates already apply at the new floor, so never lift
    // or round them a second time.
    for row in &mut pivots {
        if row.get("fromRecipe").is_some() { continue; }
        if let Some(&b)=row["bone"].as_str().and_then(|name|bone_index.get(name)) {
            let p=bones[b].rest;
            row["fromRecipe"]=json!(lay.bones[b].position);
            row["toRecipe"]=json!([p[0],p[1]-ground,p[2]]);
        }
    }
    // Bone heads are absolute rest coordinates. Changing a head preserves
    // all child positions and the mesh. Export derives fresh local transforms
    // and inverse binds from the adjusted bones.
    if let Some(overrides) = recipe.get("rig").get("pivots") {
        for (name, target) in overrides.as_object().context("rig.pivots must map exact bone names to [x,y,z]")? {
            let &b = bone_index.get(name).with_context(|| format!("rig.pivots: no bone {name}"))?;
            ensure!(bones[b].parent.is_some(), "rig.pivots: {name} is the ground origin");
            let p: V3 = serde_json::from_value(target.clone()).with_context(|| format!("rig.pivots.{name} requires [x,y,z]"))?;
            let to = lift(p);
            ensure!(to.iter().all(|x| (*x as f32).is_finite()), "rig.pivots.{name} exceeds the export range");
            let from = bones[b].rest;
            bones[b].rest = to;
            pivots.retain(|row| row["bone"] != name.as_str());
            pivots.push(json!({"bone": name, "source":"rig.pivots", "from":from, "to":to, "shift":len(sub(to,from)),
                "fromRecipe":[from[0],from[1]-ground,from[2]],"toRecipe":p}));
        }
    }
    let contacts: Vec<(String, V3)> = lay.contacts.iter().map(|(k, p)| (k.clone(), lift(*p))).collect();
    Ok((bones, pivots, contacts))
}

/// Skeleton-only preview for motion studies. Layout still resolves generator
/// mounts and authored contacts. No field is sampled or skinned, so automatic
/// pivots and mesh-derived heel, toe and sole contacts require a full build.
/// Use this asset for joint sampling only, never export or mesh diagnostics.
pub fn draft(recipe: &Recipe) -> Result<Asset> {
    let lay = layout(recipe)?;
    let bone_index = index_bones(&lay);
    let (floor, source) = match lay.contacts.iter().map(|(_, p)| p[1]).reduce(f64::min) {
        Some(y) => (y, "contacts"),
        None => (lay.bones.iter().filter(|b| b.parent.is_some())
            .map(|b| b.position[1]).reduce(f64::min).unwrap_or(0.0), "bones"),
    };
    let ground = -floor;
    let (bones, pivots, contacts) = skeleton(recipe, &lay, &bone_index, ground, |_| vec![])?;
    let report = json!({
        "draft": true, "name": recipe.name(), "bones": bones.len(), "pivots": pivots,
        "vertices": 0, "triangles": 0, "groundShift": ground, "groundSource": source,
        "note": "Skeleton preview. Ground uses the lowest authored contact or the lowest layout joint. Automatic pivot centering and mesh-derived foot contacts require a full build."
    });
    let asset = Asset {
        name: recipe.name().to_string(), positions: vec![], normals: vec![], colors: vec![], preview_roughness: None,
        indices: vec![], skin_index: vec![], skin_weight: vec![], bones, bone_index, contacts,
        regions: lay.regions.clone(), region: vec![], shapes: vec![], felt: Default::default(), mesh_start: vec![], lent: vec![], layout: lay, report, ground, unsculpted: None, uncaged: None, reshape: None, rests: vec![], rings: Default::default(), cover: vec![],
    };
    if asset.layout.cages.is_empty() { Ok(asset) } else { crate::cage::apply(asset, None) }
}

/// The ground direction a limb's foot faces, as (x, z): +Z unless its mount
/// frame is turned more than a degree about the vertical axis.
fn foot_heading(spine: Option<&gb_core::Spine>, limb: &Value) -> [f64; 2] {
    let axes = crate::layout::mount_axes(spine, limb.get("mount").unwrap_or(&Value::Null)).ok().flatten();
    match axes {
        Some(a) if a[2][0].hypot(a[2][2]) > 1e-9 && (a[2][0].atan2(a[2][2]).to_degrees()).abs() > 1.0 => {
            let n = a[2][0].hypot(a[2][2]);
            [a[2][0] / n, a[2][2] / n]
        }
        _ => [0.0, 1.0],
    }
}

/// Feet as built: heel, sole and toe from the vertices the foot bone carries
/// (the Python underside_contacts), so the motion plants the real sole.
pub(crate) fn fit_contacts(lay: &Layout, bones: &[Bone], bone_index: &HashMap<String, usize>, positions: &[f32], skin_index: &[u16], skin_weight: &[f32], contacts: &mut Vec<(String, V3)>) -> Result<serde_json::Map<String, Value>> {
    let mut fitted_contacts = serde_json::Map::new();
    for (key, limb) in &lay.limbs {
        if !limb.role.to_ascii_lowercase().contains("leg") { continue; }
        let (sampled_bones, source) = contact_diagnostic_bones(limb, bones, bone_index);
        let pts: Vec<V3> = contact_diagnostic_vertices(skin_index, skin_weight, &sampled_bones).into_iter()
            .map(|v| [positions[3 * v] as f64, positions[3 * v + 1] as f64, positions[3 * v + 2] as f64]).collect();
        if pts.len() < 3 {
            fitted_contacts.insert(key.clone(),json!({"state":"unavailable","samples":pts.len(),"source":source}));
            if limb.tip_contacts == TipContacts::TipMesh {
                return Err(gb_core::diagnostic::Diagnostic::error("rig.insufficientTipMeshContactVertices", key.as_str(), format!("/limbs/{}/tip/contactMode",limb.source_index),
                    format!("tip.contactMode tipMesh needs at least 3 vertices dominated by the tip subtree; found {}", pts.len()), Some(serde_json::json!(pts.len())), serde_json::json!({"type":"integer","minimum":3})).into());
            }
            continue;
        }
        let low = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        if source == "terminalHostProxy" {
            // The low point is useful evidence, but a 15% band of this
            // terminal host can reach up the ankle. Do not infer heel/toe
            // positions from it or replace authored anatomical markers.
            fitted_contacts.insert(key.clone(), json!({"state":"measured","samples":pts.len(),"source":source,
                "minimumSurfaceY":low,"note":"terminal-host skin proxy; authored anatomical markers unchanged"}));
            continue;
        }
        let high = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        let band: Vec<&V3> = pts.iter().filter(|p| p[1] <= low + 0.15 * (high - low)).collect();
        let nb = band.len() as f64;
        let sole = [band.iter().map(|p| p[0]).sum::<f64>() / nb, low, band.iter().map(|p| p[2]).sum::<f64>() / nb];
        // Heel and toe are the rearmost and foremost points of the sole along
        // the way the foot faces: +Z, or on a turned trunk the heading its
        // mount frame carries (a world-frame mount keeps +Z).
        let facing = foot_heading(lay.spine.as_deref(), &limb.resolved);
        let along = |p: &&V3| p[0] * facing[0] + p[2] * facing[1];
        let heel = **band.iter().min_by(|a, b| along(a).partial_cmp(&along(b)).unwrap()).unwrap();
        let toe = **band.iter().max_by(|a, b| along(a).partial_cmp(&along(b)).unwrap()).unwrap();
        let mut measured=json!({"state":"measured","samples":pts.len(),"source":source});
        for (name, p) in [("heel", heel), ("sole", sole), ("toe", toe)] {
            let k = format!("{key}.{name}");
            let authored=contacts.iter().find(|c|c.0==k).map(|c|c.1);
            measured[name]=json!({"mesh":p,"declared":authored,"distance":authored.map(|a|len(sub(a,p)))});
            if limb.tip_contacts==TipContacts::Anatomical {continue;}
            match contacts.iter_mut().find(|c| c.0 == k) { Some(c) => c.1 = p, None => contacts.push((k, p)) }
        }
        fitted_contacts.insert(key.clone(),measured);
    }
    Ok(fitted_contacts)
}

/// Upper bound on explicitly requested smoothing iterations. Zero disables smoothing.
pub const MAX_SMOOTHING: usize = 100;

pub fn validate_smoothing(value: f64, path: &str) -> Result<usize> {
    if !(value.is_finite()&&value>=0.0&&value.fract()==0.0&&value<=MAX_SMOOTHING as f64){
        return Err(gb_core::diagnostic::Diagnostic::error("rig.smoothingLimit","smoothing",path,"smoothing rounds outside supported whole count",Some(if value.is_finite(){serde_json::json!(value)}else{serde_json::json!(value.to_string())}),serde_json::json!({"type":"integer","minimum":0,"maximum":MAX_SMOOTHING})).into());
    }
    Ok(value as usize)
}

fn smoothing_rounds(recipe: &Recipe, opts: &AssembleOptions) -> Result<usize> {
    if let Some(n) = opts.smoothing {
        if n>MAX_SMOOTHING {return Err(gb_core::diagnostic::Diagnostic::error("rig.smoothingLimit","smoothing","--smoothing","smoothing rounds outside supported whole count",Some(serde_json::json!(n)),serde_json::json!({"type":"integer","minimum":0,"maximum":MAX_SMOOTHING})).into());}
        return Ok(n);
    }
    let clay = recipe.get("clay");
    match clay.get("smoothing") {
        Some(value) => validate_smoothing(value.as_f64().with_context(||
            format!("clay.smoothing requested {value}; limit is {MAX_SMOOTHING} whole rounds (minimum 0)"))?, "/clay/smoothing"),
        None => Ok(3),
    }
}

pub fn assemble(recipe: &Recipe, opts: &AssembleOptions) -> Result<Asset> {
    smoothing_rounds(recipe, opts)?;
    let t_layout = std::time::Instant::now();
    let recipe = &*recipe.expanded()?;
    let lay = layout(recipe)?;
    let layout_ms = t_layout.elapsed().as_millis() as u64;
    let mut asset = assemble_layout_inner(recipe, opts, lay, true, None)?;
    asset.report["timings"]["layout"] = json!(layout_ms);
    if !opts.uncaged { crate::cover::append(&mut asset)?; }
    Ok(asset)
}

/// Complete the build after inspecting its resolved layout for blockers.
pub fn assemble_layout(recipe: &Recipe, opts: &AssembleOptions, lay: Layout) -> Result<Asset> {
    // A caller-supplied layout need not be identical to a fresh recipe layout.
    let mut asset = assemble_layout_inner(recipe, opts, lay, false, None)?;
    if !opts.uncaged { crate::cover::append(&mut asset)?; }
    Ok(asset)
}

/// One independent field, before vertex offsets, grounding or any whole-skin
/// edits. Only the unsculpted first pass of this build can hand one back.
struct ClaySurface {
    mesh: gb_clay::ClayMesh,
    skin: crate::skin::Skin,
    levels: Vec<u8>,
    grid: [usize; 3],
    finer: Vec<Value>,
}

fn assemble_layout_inner(recipe: &Recipe, opts: &AssembleOptions, mut lay: Layout,
    reuse_untouched: bool, mut keep: Option<&mut [Option<ClaySurface>]>) -> Result<Asset> {
    let recipe = &*recipe.expanded()?;
    let t0 = std::time::Instant::now();
    let clay = recipe.get("clay");
    let voxel = opts.voxel.unwrap_or_else(|| json::f(clay, "voxel", 0.008));
    let smoothing = smoothing_rounds(recipe, opts)?;
    let falloff = opts.falloff.unwrap_or_else(|| json::f(clay, "weightFalloff", 0.012));

    // Sculpting edits the clay, never the skeleton: joints are fitted to the
    // unsculpted build.
    let has_sculpt = !lay.sculpt.is_empty() && opts.sculpt != SculptMode::Off;
    let mut retained: Vec<Option<ClaySurface>> = if reuse_untouched && has_sculpt && !lay.independent.is_empty() {
        let changed: std::collections::HashSet<usize> = lay.sculpt.iter().map(|o| sculpt_field(&lay, o)).collect();
        if lay.shells.iter().any(|id| !changed.contains(id)) {
            std::iter::repeat_with(|| None).take(lay.independent.len() + 1).collect()
        } else { vec![] }
    } else { vec![] };
    let unsculpted = if !has_sculpt { None } else {
        // The canonical layout came straight from this recipe. Clone it for
        // the first pass so even opaque primitive SDF/weight closures, field
        // numbering, joins and bone order are exactly the same in both passes.
        // The only later layout edit is grounding the sculpt masks.
        let base_layout = if retained.is_empty() { crate::layout::layout(recipe)? } else { lay.clone() };
        let keep = if retained.is_empty() { None } else { Some(retained.as_mut_slice()) };
        Some(Box::new(assemble_layout_inner(recipe, &AssembleOptions { sculpt: SculptMode::Off, uncaged: true, ..opts.clone() }, base_layout, false, keep)?))
    };
    if let Some(base) = &unsculpted { lay_sculpt_paths(&mut lay, base, voxel)?; }
    let bone_index = index_bones(&lay);
    // Separate fields guarantee independent vertices and influences even
    // where the surfaces overlap. Preserve primitive order within each field.
    // Local refinement samples the same field: it cannot remove a bridge
    // made by the base-grid distal fillet. Allow an explicit physical
    // radius on selected resolved joins without changing their root blend.
    let floor_overrides = clay.get("joinFloor").map(|v| v.as_object().ok_or_else(||
        crate::sculpt::err("recipe.invalidField", recipe.name(), "/clay/joinFloor".into(),
            "joinFloor must map resolved join root bone names to nonnegative distances".into(),
            Some(v.clone()), serde_json::json!({"type":"object","additionalProperties":{"type":"number","minimum":0}})))).transpose()?;
    if let Some(overrides) = floor_overrides {
        for (name, value) in overrides {
            let path = format!("/clay/joinFloor/{}", gb_core::diagnostic::pointer(name));
            if !lay.join_bones.contains(name) {
                return Err(crate::sculpt::err("recipe.invalidField", recipe.name(), path,
                    format!("{name} is not a resolved clay join root"),
                    Some(serde_json::json!(name)), serde_json::json!({"enum":lay.join_bones})));
            }
            if !value.as_f64().is_some_and(|v| v.is_finite() && v >= 0.0) {
                return Err(crate::sculpt::err("recipe.invalidField", recipe.name(), path,
                    "join floor must be a finite nonnegative distance in recipe units".into(),
                    Some(value.clone()), serde_json::json!({"type":"number","minimum":0})));
            }
        }
    }
    let joins: Vec<gb_clay::Join> = lay.joins.iter().zip(&lay.join_bones).map(|(j, name)| gb_clay::Join {
        floor: floor_overrides.and_then(|m| m.get(name)).and_then(Value::as_f64).unwrap_or(2.0 * voxel),
        ..j.clone()
    }).collect();
    let diffusion = recipe.get("skin").get("diffusion")
        .map(|v| crate::diffusion::Diffusion::parse(v, &bone_index)).transpose()?;
    // Which regions may share weights: each instance with its host, and the
    // authored weld and overlap targets. Clear connections never do.
    let connected = json::s(recipe.get("skin"), "transfer") == Some("connected");
    let graph = crate::connect::region_graph(&lay, recipe);
    let mut lost: Vec<(u32, u32, u32, f32)> = vec![];
    let mut fields = vec![vec![]; lay.independent.len() + 1];
    let mut field_regions: Vec<Vec<u32>> = vec![vec![]; lay.independent.len() + 1];
    for ((&id, prim), &r) in lay.shells.iter().zip(&lay.primitives).zip(&lay.prim_region) {
        fields[id].push(prim.clone());
        field_regions[id].push(r);
    }
    let mut region: Vec<u32> = vec![];
    let (mut positions, mut indices) = (vec![], vec![]);
    let (mut skin_index, mut skin_weight, mut tones) = (vec![], vec![], vec![]);
    let mut field_time = t0.elapsed();
    let mut mesh_time = std::time::Duration::ZERO;
    let mut skin_time = std::time::Duration::ZERO;
    let mut dims = [0; 3];
    let mut shells = vec![];
    let mut applied: Vec<Value> = vec![];
    let mut finer: Vec<Value> = vec![];
    // How many times the clay under each vertex was halved, up to the last that was.
    let mut levels: Vec<u8> = vec![];
    let mut sculpt_ms = 0.0;
    for (id, field) in fields.iter().enumerate() {
        let prims = if lay.independent.is_empty() { &lay.primitives } else { field };
        let prim_regions = if lay.independent.is_empty() { &lay.prim_region } else { &field_regions[id] };
        if id == 0 && prims.is_empty() && !lay.independent.is_empty() { continue; }
        if id > 0 && prims.is_empty() {
            // Plates and kept models bring their own surface, so there may be no clay.
            let name = &lay.independent[id - 1];
            if lay.meshes.iter().any(|m| m.tag == *name) { continue; }
            anyhow::bail!("independent surface {name} has no shapes");
        }
        let start = std::time::Instant::now();
        let ops: Vec<&crate::sculpt::SculptOp> = if opts.sculpt == SculptMode::Off { vec![] } else {
            lay.sculpt.iter().filter(|o| sculpt_field(&lay, o) == id).collect()
        };
        // An op whose selection is empty (say, an intersection of disjoint
        // masks) changes nothing in either mode: report it, build as without.
        let (ops, empty): (Vec<_>, Vec<_>) = ops.into_iter().partition(|o| !o.op.bounds().is_some_and(|b| b.is_empty()));
        for o in &empty {
            applied.push(json!({"name": o.name, "id": o.id, "index": o.index, "field": id, "visited": 0, "changed": 0,
                "maxChange": 0.0, "changedBounds": null, "empty": true}));
        }
        let saved = if ops.is_empty() { retained.get_mut(id).and_then(Option::take) } else { None };
        let surface = if let Some(saved) = saved { saved } else {
            let detail = crate::detail::within(&lay.detail, prims, prim_regions, &ops.iter().map(|o| &o.op).collect::<Vec<_>>());
            let mut bounds = primitive_bounds(prims, voxel);
            // Room for finer clay out to the end of the body, on the same grid lines.
            if let Some(n) = detail.iter().map(|d| d.levels).max() { let pad = (n + 1) as f64 * voxel; bounds = gb_clay::Bounds::padded(bounds.min, bounds.max, pad); }
            let mut grid = if ops.is_empty() { Grid::new(bounds, voxel)? } else { Grid::new_dense(sculpt_bounds(bounds, &ops, voxel), voxel)? };
            let mut list: Vec<gb_clay::sculpt::Op> = vec![];
            grid.sample(prims, &joins)?;
            if !ops.is_empty() {
                list = ops.iter().map(|o| o.op.clone()).collect();
                let s = std::time::Instant::now();
                let done = gb_clay::sculpt::apply(&mut grid, prims, &list, opts.sculpt == SculptMode::Dense)?;
                let ms = s.elapsed().as_secs_f64() * 1e3;
                for (o, a) in ops.iter().zip(done) {
                    applied.push(json!({"name": o.name, "id": o.id, "index": o.index, "field": id, "visited": a.visited, "changed": a.changed,
                        "maxChange": a.max_change, "changedBounds": a.bounds.map(|b| json!({"min": b.min, "max": b.max}))}));
                }
                sculpt_ms += ms;
            }
            let patches = if detail.is_empty() { vec![] } else { gb_clay::nest::sample(&grid, &detail, prims, &joins, &list)? };
            let finer = patches.iter().map(|p| json!({"voxel": p.voxel, "grid": p.cells, "samples": p.cells.map(|c| c + 1).iter().product::<usize>(), "box": [p.bounds.min, p.bounds.max]})).collect();
            field_time += start.elapsed();
            let start = std::time::Instant::now();
            let mesh = mesh_nested(&grid, &patches, smoothing)?;
            mesh_time += start.elapsed();
            if id > 0 && mesh.indices.is_empty() {
                let name = &lay.independent[id - 1];
                let finest_voxel = patches.iter().map(|p| p.voxel).fold(voxel, f64::min);
                return Err(EmptyIndependentSurface { name: name.clone(), voxel, finest_voxel }.into());
            }
            let start = std::time::Instant::now();
            let transfer = crate::skin::Transfer { regions: prim_regions, allowed: &graph, prune: connected };
            let mut skin = skin_clay(&mesh.positions, prims, &joins, &bone_index, falloff, voxel, voxel * 0.2, Some(&transfer))?;
            let own: Vec<u8> = if patches.is_empty() { vec![] } else { mesh.positions.chunks_exact(3).map(|p| gb_clay::nest::level(&patches, [p[0] as f64, p[1] as f64, p[2] as f64])).collect() };
            if let Some(d) = &diffusion {
                d.apply(&mesh.positions, &mesh.indices, prims, &bone_index, &mut skin, &own, Some(&transfer))?;
            }
            skin_time += start.elapsed();
            ClaySurface { mesh, skin, levels: own, grid: grid.dims, finer }
        };
        // The same concatenation and report ordering for rebuilt and reused
        // fields. Local lost-weight vertex IDs must follow a changed earlier
        // field's vertex count, and even untouched clay is grounded anew.
        if id == 0 {
            dims = surface.grid;
        } else {
            shells.push(json!({"name": &lay.independent[id - 1], "grid": surface.grid,
                "vertices": surface.mesh.positions.len()/3, "triangles": surface.mesh.indices.len()/3}));
        }
        if !surface.levels.is_empty() { levels.resize(positions.len() / 3, 0); levels.extend_from_slice(&surface.levels); }
        let offset = (positions.len() / 3) as u32;
        lost.extend(surface.skin.lost.iter().map(|&(v, a, b, w)| (v + offset, a, b, w)));
        region.extend(surface.skin.nearest.iter().map(|&k| prim_regions.get(k as usize).copied().unwrap_or(0)));
        // Never retain a field targeted by an enabled sculpt op, even if
        // its mask now appears empty. A path can change its bounds on the
        // fitted surface; only the op's field assignment is stable.
        if let Some(keep) = keep.as_deref_mut().filter(|_| !lay.sculpt.iter().any(|o| sculpt_field(&lay, o) == id)) {
            positions.extend_from_slice(&surface.mesh.positions);
            indices.extend(surface.mesh.indices.iter().map(|&i| i + offset));
            skin_index.extend_from_slice(&surface.skin.index);
            skin_weight.extend_from_slice(&surface.skin.weight);
            tones.extend_from_slice(&surface.skin.tones);
            finer.extend(surface.finer.iter().cloned());
            keep[id] = Some(surface);
        } else {
            positions.extend(surface.mesh.positions);
            indices.extend(surface.mesh.indices.into_iter().map(|i| i + offset));
            skin_index.extend(surface.skin.index);
            skin_weight.extend(surface.skin.weight);
            tones.extend(surface.skin.tones);
            finer.extend(surface.finer);
        }
    }
    let start = std::time::Instant::now();
    // Joints are centred, and feet fitted, on the skin as it is without the spread: how widely
    // skin blends says nothing about where a joint is.
    let mut plain = crate::spread::wanted(&lay).then(|| (skin_index.clone(), skin_weight.clone()));
    let spread = if plain.is_none() { vec![] } else {
        crate::spread::apply(&lay, &bone_index, &crate::spread::Surface { positions: &positions, indices: &indices, region: &region, allowed: &graph }, &mut skin_index, &mut skin_weight)?
    };
    skin_time += start.elapsed();
    let mut mesh_start = vec![];
    for (mi, m) in lay.meshes.iter().enumerate() {
        let vo = (positions.len() / 3) as u32;
        mesh_start.push(vo as usize);
        region.extend(std::iter::repeat(lay.mesh_region.get(mi).copied().unwrap_or(0)).take(m.positions.len() / 3));
        let n = m.positions.len() / 3;
        positions.extend_from_slice(&m.positions);
        for v in 0..n {
            let mut acc: Vec<(String, f64)> = vec![];
            for (name, w) in &m.weights[v] {
                if let Some(e) = acc.iter_mut().find(|(k, _)| k == name) { e.1 += w } else { acc.push((name.clone(), *w)) }
            }
            let (mut i4, mut w4) = ([0u16; 4], [0f32; 4]);
            write_influences(&acc, &bone_index, &mut i4, &mut w4)?;
            skin_index.extend_from_slice(&i4);
            skin_weight.extend_from_slice(&w4);
            tones.push(m.tone.unwrap_or(CLAY_TONE));
        }
        indices.extend(m.indices.iter().map(|i| i + vo));
    }
    if let Some((index, weight)) = &mut plain {
        // Meshes that came after the clay, glides and paint are as in the skin itself.
        index.extend_from_slice(&skin_index[index.len()..]);
        weight.extend_from_slice(&skin_weight[weight.len()..]);
        crate::glide::blend(&lay, &bone_index, &positions, &indices, &region, index, weight, 1.5 * falloff);
        crate::paint::paint(recipe.get("skin"), &lay.bones, &bone_index, &positions, &indices, &levels, index, weight)?;
    }
    let (glides, lent) = crate::glide::blend(&lay, &bone_index, &positions, &indices, &region, &mut skin_index, &mut skin_weight, 1.5 * falloff);
    // Painted weights: the recipe's `skin.paint` strokes, in order.
    let t_paint = std::time::Instant::now();
    let painted = crate::paint::paint(recipe.get("skin"), &lay.bones, &bone_index, &positions, &indices, &levels, &mut skin_index, &mut skin_weight)?;
    skin_time += t_paint.elapsed();
    let colors: Vec<f32> = tones.iter().flat_map(|&t| { let c = srgb_to_linear(t) as f32; [c, c, c] }).collect();

    let mut min_y = f32::INFINITY;
    for v in positions.chunks_exact(3) { min_y = min_y.min(v[1]); }
    let ground = -(min_y as f64);
    for v in positions.chunks_exact_mut(3) { v[1] = (v[1] as f64 + ground) as f32; }
    let (plain_index, plain_weight) = plain.as_ref().map_or((&skin_index, &skin_weight), |(i, w)| (i, w));
    let (bones, pivots, mut contacts) = skeleton(recipe, &lay, &bone_index, ground, |bones| match &unsculpted {
        // The unsculpted build's centred pivots, at this build's ground.
        Some(base) => {
            let rows: Vec<Value> = base.report["pivots"].as_array().cloned().unwrap_or_default();
            for row in rows.iter().filter(|r| r.get("to").is_some()) {
                let Some(&b) = row["bone"].as_str().and_then(|n| bone_index.get(n)) else { continue };
                let r = base.bones[b].rest;
                // Exact when the grounds agree, as with an empty selection.
                bones[b].rest = [r[0], r[1] + (ground - base.ground), r[2]];
            }
            rows
        }
        None => centre_pivots(recipe, &lay, bones, &positions, &indices, plain_index, plain_weight),
    })?;
    let fitted_contacts = fit_contacts(&lay, &bones, &bone_index, &positions, plain_index, plain_weight, &mut contacts)?;
    let draft = opts.uncaged && opts.sculpt == SculptMode::Off && !lay.sculpt.is_empty();
    lay_paths(&mut lay, &positions, &indices, &region, mesh_start.first().copied().unwrap_or(positions.len() / 3), ground, voxel, draft)?;
    // Loose areas last: pivots and feet are fitted to the skin without them.
    let areas: Vec<(usize, &crate::loose::Area)> = lay.loose.iter().map(|a| (bone_index[&a.bone], a)).collect();
    let skin = crate::loose::Skin { indices: &indices, pieces: &mesh_start, region: &region, regions: &lay.regions,
        rest: if areas.is_empty() { vec![] } else { positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64 - ground, p[2] as f64]).collect() },
        bones: bones.iter().map(|b| [b.rest[0], b.rest[1] - ground, b.rest[2]]).collect(),
        parents: bones.iter().map(|b| b.parent).collect(), voxel };
    let firm = (!areas.is_empty() && !lay.cages.is_empty() && !opts.uncaged).then(|| (skin_index.clone(), skin_weight.clone()));
    let loose = crate::loose::bind(&areas, &skin, &mut skin_index, &mut skin_weight)?;
    let normals = vertex_normals(&positions, &indices);
    let (lo, hi) = bounds_of(&positions);
    let mut report = json!({
        "name": recipe.name(),
        "voxel": voxel,
        "paint": painted, "fittedContacts":fitted_contacts,
        "thinFeatures": thin_features(lay.primitives.iter().zip(&lay.prim_region).map(|(q, &r)| (q, crate::detail::size(&lay.detail, q, r, voxel)))),
        "pivots": pivots,
        "partFits": lay.fits,
        "grid": dims,
        "independentSurfaces": shells,
        "vertices": positions.len() / 3,
        "triangles": indices.len() / 3,
        "primitives": lay.primitives.len(),
        "bones": bones.len(),
        "groundShift": ground,
        "bounds": {"min": lo, "max": hi},
        "timings": {
            "layout": 0,
            "field": field_time.as_millis() as u64,
            "sculpt": sculpt_ms.round() as u64,
            "mesh": mesh_time.as_millis() as u64,
            "skin": skin_time.as_millis() as u64,
            "total": t0.elapsed().as_millis() as u64,
        },
    });
    if floor_overrides.is_some() {
        report["clayJoinFloors"] = json!(joins.iter().zip(&lay.join_bones).map(|(j, name)| json!({
            "bone": name, "floor": j.floor.min(j.k), "rootBlend": j.k, "rootReach": j.reach,
            "explicit": floor_overrides.is_some_and(|m| m.contains_key(name))
        })).collect::<Vec<_>>());
    }
    if !finer.is_empty() { report["finerClay"] = json!(finer); }
    if !spread.is_empty() { report["skinSpread"] = json!(spread); }
    if !lay.sculpt_entries.is_empty() {
        let mode = match opts.sculpt { SculptMode::Bounded => "bounded", SculptMode::Dense => "dense", SculptMode::Off => "off" };
        report["sculpt"] = json!({"mode": mode, "ms": sculpt_ms, "ops": lay.sculpt_entries, "applied": applied});
    }
    if !loose.is_empty() { report["loose"] = json!(loose); }
    if diffusion.is_some() { report["diffusion"] = recipe.get("skin")["diffusion"].clone(); }
    if !glides.is_null() { report["glides"] = glides; }
    report["skinTransfer"] = skin_transfer(&lay, &graph, ground, &bones, &bone_index, &positions, &region, &skin_index, &skin_weight, &lost, connected);
    let shapes: Vec<Shape> = lay.shapes.iter().map(|s| shape_moves(s, &positions, &normals, &indices, ground)).collect();
    if let Some((s, authored)) = shapes.iter().zip(&lay.shapes).filter(|(_, s)| !draft && s.stretch.is_none()).find(|(s,_)| s.moves.iter().flatten().all(|x| *x == 0.0)) {
        return Err(gb_core::diagnostic::Diagnostic::error("shape.missesSkin",s.name.as_str(),authored.source_path.clone(),
            "shape moves nothing: its masks miss the skin",Some(json!(0)),json!({"type":"integer","minimum":1})).into());
    }
    let asset = Asset {
        name: recipe.name().to_string(), positions, normals, colors, preview_roughness: None, indices, skin_index, skin_weight,
        bones, bone_index, contacts, regions: lay.regions.clone(), region, shapes, felt: Default::default(), mesh_start, lent, layout: lay, report, ground, unsculpted, uncaged: None, reshape: None, rests: vec![], rings: Default::default(), cover: vec![],
    };
    let mut asset = if opts.uncaged || asset.layout.cages.is_empty() { asset } else { crate::cage::apply(asset, firm)? };
    if !opts.uncaged { crate::rings::apply(&mut asset, recipe)?; }
    if !draft { crate::stretch::apply(&mut asset)?; crate::pads::apply(&mut asset)?; crate::glide::shapes(&mut asset); crate::soft::apply(&mut asset)?; }
    crate::invariants::validate(&asset)?;
    Ok(asset)
}

/// Put the sculpt stack's paths on the skin as it is before the stack.
fn lay_sculpt_paths(lay: &mut Layout, base: &Asset, voxel: f64) -> Result<()> {
    let drawn = |o: &crate::sculpt::SculptOp| o.op.mask.has_path() || o.op.protect.iter().any(|p| p.0.has_path());
    if !lay.sculpt.iter().any(drawn) { return Ok(()); }
    let clay = base.mesh_start.first().copied().unwrap_or(base.vertex_count());
    let at = |i: usize| [base.positions[3 * i] as f64, base.positions[3 * i + 1] as f64 - base.ground, base.positions[3 * i + 2] as f64];
    let mut shell_of = vec![0; lay.regions.len()];
    if !lay.independent.is_empty() { for (&s, &r) in lay.shells.iter().zip(&lay.prim_region) { shell_of[r as usize] = s; } }
    let fields: Vec<usize> = lay.sculpt.iter().map(|o| sculpt_field(lay, o)).collect();
    let mut made: HashMap<(usize, Option<u32>), crate::sculpt::Ground> = HashMap::new();
    for (o, field) in lay.sculpt.iter_mut().zip(fields).filter(|o| drawn(o.0)) {
        // The clay this op edits, and no other.
        let on = made.entry((field, o.target)).or_insert_with(|| {
            let faces: Vec<_> = base.indices.chunks_exact(3).map(|f| ([f[0], f[1], f[2]], base.region[f[0] as usize]))
                .filter(|(f, r)| (f[0] as usize) < clay && o.target.map_or(shell_of[*r as usize] == field, |t| t == *r)).collect();
            crate::sculpt::Ground::new(&at, &faces, clay, 2.0 * voxel, false)
        });
        on.lay(&mut o.op.mask, &o.name, &lay.regions)?;
        for p in &mut o.op.protect { on.lay(&mut p.0, &o.name, &lay.regions)?; }
        if let (Some(b), Some(e)) = (o.op.bounds(), lay.sculpt_entries.iter_mut().find(|e| e.name == o.name)) { e.bounds = [b.min, b.max]; }
    }
    Ok(())
}

/// Put every other path on the finished skin, plates and imported meshes
/// included. In a `draft`, which has no sculpting yet, one can cross a gap.
#[allow(clippy::too_many_arguments)]
fn lay_paths(lay: &mut Layout, positions: &[f32], indices: &[u32], region: &[u32], split: usize, ground: f64, voxel: f64, draft: bool) -> Result<()> {
    let mut masks: Vec<(&str, &mut gb_clay::sculpt::Mask)> = vec![];
    for s in &mut lay.shapes {
        for o in &mut s.ops { masks.push((&s.name, &mut o.mask)); masks.extend(o.protect.iter_mut().map(|p| (s.name.as_str(), &mut p.0))); }
        if let Some(m) = &mut s.moves { masks.extend(m.firm.iter_mut().map(|p| (s.name.as_str(), &mut p.0))); }
    }
    for a in &mut lay.loose { masks.push((&a.name, &mut a.mask)); masks.extend(a.firm.iter_mut().map(|p| (a.name.as_str(), &mut p.0))); }
    for s in &mut lay.soft { masks.push((&s.name, &mut s.mask)); masks.extend(s.firm.iter_mut().map(|m| (s.name.as_str(), &mut m.0))); }
    for p in &mut lay.pads { masks.push((&p.name, &mut p.mask)); masks.extend(p.firm.iter_mut().map(|m| (p.name.as_str(), &mut m.0))); }
    for c in &mut lay.material { masks.extend(c.masks.iter_mut().chain(c.protect.iter_mut().map(|p| &mut p.0)).map(|m| (c.name.as_str(), m))); }
    for c in &mut lay.cages { if let Some(m) = &mut c.mask { masks.push((&c.name, m)); } }
    masks.retain(|m| m.1.has_path());
    if masks.is_empty() { return Ok(()); }
    let at = |i: usize| [positions[3 * i] as f64, positions[3 * i + 1] as f64 - ground, positions[3 * i + 2] as f64];
    let faces: Vec<_> = indices.chunks_exact(3).map(|f| ([f[0], f[1], f[2]], region[f[0] as usize])).collect();
    let on = crate::sculpt::Ground::new(&at, &faces, split, 2.0 * voxel, draft);
    for (name, m) in masks { on.lay(m, name, &lay.regions)?; }
    Ok(())
}

/// The field an operation edits: its target region's, else the body's.
fn sculpt_field(lay: &Layout, op: &crate::sculpt::SculptOp) -> usize {
    if lay.independent.is_empty() { return 0; }
    op.target.and_then(|r| lay.prim_region.iter().position(|&q| q == r)).map(|i| lay.shells[i]).unwrap_or(0)
}

/// The field's box grown to hold every operation's box, by whole voxels so
/// the lattice of the unsculpted field is kept.
fn sculpt_bounds(base: gb_clay::Bounds, ops: &[&crate::sculpt::SculptOp], voxel: f64) -> gb_clay::Bounds {
    let mut b = base;
    for o in ops {
        let Some(ob) = o.op.bounds().filter(|b| !b.is_empty()) else { continue };
        for k in 0..3 {
            if ob.min[k] < b.min[k] { b.min[k] -= ((b.min[k] - ob.min[k]) / voxel).ceil() * voxel; }
            b.max[k] = b.max[k].max(ob.max[k]);
        }
    }
    b
}

/// Primitives whose thickest cross-section spans fewer than ~2.5 voxels come
/// out stair-stepped or broken. The measured thickness and voxel are listed by tag.
pub fn thin_features<'a>(prims: impl Iterator<Item = (&'a gb_clay::Prim, f64)>) -> Value {
    use gb_clay::Shape;
    let mut worst: std::collections::BTreeMap<String, (f64, f64)> = Default::default();
    for (p, voxel) in prims {
        if p.subtract { continue; }
        let r = match &p.shape {
            Shape::RoundCone { r1, r2, .. } => r1.max(*r2),
            Shape::Ellipsoid { radii, .. } => radii[0].min(radii[1]).min(radii[2]),
            Shape::Loft { rings } => rings.iter().map(|g| g.ra.min(g.rb)).fold(0.0, f64::max),
            Shape::SectionLoft { rings } => rings.iter().map(|g| (g.ring.ra + g.ra_neg).min(g.ring.rb + g.rb_neg) / 2.0).fold(0.0, f64::max),
            _ => continue,
        };
        let e = worst.entry(p.tag.clone()).or_insert((f64::INFINITY, voxel));
        if r / voxel < e.0 / e.1 { *e = (r, voxel); }
    }
    Value::Array(worst.into_iter().filter(|(_, (r, voxel))| 2.0 * r < 2.5 * voxel).map(|(tag, (r, voxel))| json!({
        "tag": tag, "thickness": (2.0 * r * 1e4).round() / 1e4, "voxel": voxel
    })).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_pass_keeps_only_fields_with_no_enabled_sculpt_target() {
        let recipe=Recipe(json!({
            "format":"globberator.recipe",
            "spine":[{"id":"a","z":-0.4,"y":0.5,"w":0.15,"h":0.12},
                     {"id":"b","z":0.0,"y":0.5,"w":0.2,"h":0.15},
                     {"id":"c","z":0.4,"y":0.5,"w":0.13,"h":0.1}],
            "body":{"part":"spine_body"},
            "clay":{"voxel":0.03},
            "parts":[{"uid":"kept","part":"blob","surface":"independent","mount":{"bind":["a","b",1]},
                       "params":{"bone":true,"radii":[0.1,0.1,0.1]}},
                     {"uid":"changed","part":"blob","mirror":true,"surface":"independent","mount":{"bind":["a","b",0.5]},
                       "params":{"bone":true,"radii":[0.1,0.1,0.1]}}],
            "sculpt":{"ops":[{"id":"body","op":"inflate","mask":{"sphere":[0,0.6,0]},
                              "radius":0.2,"strength":0.02,"falloff":0.03},
                             {"id":"pair","op":"inflate","mirror":"pair","target":"changed","frame":{"joint":"changed"},
                              "mask":{"sphere":[0,0,0]},"radius":0.2,"strength":0.01,"falloff":0.03},
                             {"id":"disabled","enabled":false,"op":"inflate","target":"kept","frame":{"joint":"kept"},
                              "mask":{"sphere":[0,0,0]},"radius":0.2,"strength":0.01,"falloff":0.03}]}
        }));
        let lay=layout(&recipe).unwrap();
        let names=lay.independent.clone();
        let mut retained:Vec<Option<ClaySurface>>=std::iter::repeat_with(||None).take(names.len()+1).collect();
        let opts=AssembleOptions{sculpt:SculptMode::Off,uncaged:true,..Default::default()};
        let base=assemble_layout_inner(&recipe,&opts,lay,false,Some(&mut retained)).unwrap();
        assert!(retained[0].is_none());
        assert_eq!(names.len(),3);
        for (name, surface) in names.iter().zip(retained.iter().skip(1)) {
            assert_eq!(surface.is_some(),name=="kept","field {name}");
            if let Some(surface)=surface {
                let row=base.report["independentSurfaces"].as_array().unwrap().iter().find(|row|row["name"]==name.as_str()).unwrap();
                assert_eq!(row["vertices"],json!(surface.mesh.positions.len()/3));
                assert!(!surface.mesh.indices.is_empty());
            }
        }
    }

    #[test]
    fn pivot_report_recipe_coordinates_are_exact_and_floor_independent() {
        let recipe=Recipe(json!({
            "format":"globberator.recipe",
            "spine":[{"id":"a","z":-1,"y":2,"w":0.1,"h":0.1},{"id":"b","z":0,"y":2,"w":0.1,"h":0.1},{"id":"c","z":1,"y":2,"w":0.1,"h":0.1}],
            "rig":{"pivots":{"chest":[0.00123456789,2.253456789,0.1]}},
            "limbs":[{"uid":"leg","role":"leg","mirror":false,"mount":{"bind":["a","b",1]},
                "segments":[[0,-1,0]],"radii":[0.1,0.1],"tip":{"part":"prims","params":{"shapes":[{"type":"cone","a":[0,0.020000000000000004,0],"b":[0,-0.09000000000000001,0.025],"r":[0.1,0.125]}],"contacts":{"heel":[0,-0.2,-0.034999999999999996],"toe":[0,-0.2,0.085]}}}}]
        }));
        let lay=layout(&recipe).unwrap();let index=index_bones(&lay);
        let b=index["leg_0"];let e=index["leg_end"];
        let d=[0.0123456789,0.,0.];let original=lay.bones[b].position;
        let (bones,rows,_)=skeleton(&recipe,&lay,&index,2.5,|bones|{
            let head=bones[b].rest;let moved=add(head,d);bones[b].rest=moved;
            vec![json!({"bone":"leg_0","from":head.map(|x|round_dp(x,4)),"to":moved.map(|x|round_dp(x,4)),"shift":round_dp(len(d),4)}),
                json!({"bone":"leg_end","shift":0.,"kept":"test"})]
        }).unwrap();
        let moved=&rows.iter().find(|row|row["bone"]=="leg_0").unwrap();
        assert_eq!(moved["fromRecipe"],json!(original));
        let p:V3=serde_json::from_value(moved["toRecipe"].clone()).unwrap();
        assert!(len(sub(p,add(original,d)))<1e-12);
        assert_eq!(moved["to"],json!(bones[b].rest.map(|x|round_dp(x,4))));
        let kept=rows.iter().find(|row|row["bone"]=="leg_end").unwrap();
        let q:V3=serde_json::from_value(kept["toRecipe"].clone()).unwrap();
        assert!(len(sub(q,lay.bones[e].position))<1e-12);
        assert!(kept.get("to").is_none());
        let override_row=rows.iter().find(|row|row["bone"]=="chest").unwrap();
        assert_eq!(override_row["toRecipe"],recipe.get("rig")["pivots"]["chest"]);
        // Simulate unsculpted report reuse at a different floor. Its exact
        // recipe coordinates must survive; an explicit override is reapplied.
        let report=rows.iter().filter(|row|row["bone"]!="chest").cloned().collect::<Vec<_>>();
        let (_,reused,_)=skeleton(&recipe,&lay,&index,3.7,|new|{
            new[b].rest=add(p,[0.,3.7,0.]);report
        }).unwrap();
        let again=reused.iter().find(|row|row["bone"]=="leg_0").unwrap();
        assert_eq!(again["toRecipe"],moved["toRecipe"]);
        assert_eq!(again["fromRecipe"],moved["fromRecipe"]);
        assert_eq!(again["to"],moved["to"]);
    }

    #[test]
    fn draft_uses_layout_contacts_and_explicit_pivots_without_a_field() {
        let mut recipe = Recipe(json!({
            "format": "globberator.recipe",
            "spine": [{"id":"a","z":-1,"y":2,"w":0.1,"h":0.1},{"id":"b","z":0,"y":2,"w":0.1,"h":0.1},{"id":"c","z":1,"y":2,"w":0.1,"h":0.1}],
            "rig": {"pivots":{"chest":[0.0,2.25,0.1]}},
            "limbs": [{"uid":"leg","role":"leg","mirror":false,"mount":{"bind":["a","b",1]},
                "segments":[[0,-1,0]], "radii":[0.1,0.1], "tip":{"part":"prims","params":{"shapes":[{"type":"cone","a":[0,0.020000000000000004,0],"b":[0,-0.09000000000000001,0.025],"r":[0.1,0.125]}],"contacts":{"heel":[0,-0.2,-0.034999999999999996],"toe":[0,-0.2,0.085]}}}}],
            "clay": {"voxel": 0}
        }));
        let a = draft(&recipe).unwrap();
        assert_eq!(a.vertex_count(), 0);
        assert!(a.indices.is_empty() && a.skin_weight.is_empty());
        assert_eq!(a.report["groundSource"], "contacts");
        assert_eq!(a.contacts.iter().map(|(_, p)| p[1]).reduce(f64::min), Some(0.0));
        assert_eq!(a.bone("root").unwrap().rest, [0.0; 3]);
        assert_eq!(a.bone("chest").unwrap().rest, [0.0, 2.25 + a.ground, 0.1]);
        assert_eq!(a.bone("leg_end").unwrap().parent, Some(a.bone_index["leg_0"]));
        assert_eq!(a.bounds().0[1], 0.0);
        recipe.0["limbs"][0]["tip"] = Value::Null;
        let b = draft(&recipe).unwrap();
        assert_eq!(b.report["groundSource"], "bones");
        assert_eq!(b.ground, -1.0);
        recipe.0["rig"]["pivots"]["root"] = json!([0,0,0]);
        assert!(draft(&recipe).is_err());
    }
}


/// Influence that crossed between regions the connection graph does not
/// link, and appendage weights found on other surfaces past each clay
/// join's root (`reach + k` along its first bone, where the clay stops
/// blending). Surfaces that hang from the appendage, such as a web anchored
/// on its joints, are its own. Shares below 1% are left out of `lost`.
#[allow(clippy::too_many_arguments)]
fn skin_transfer(lay: &Layout, graph: &[Vec<bool>], ground: f64, bones: &[Bone], bone_index: &HashMap<String, usize>, positions: &[f32], region: &[u32],
    skin_index: &[u16], skin_weight: &[f32], lost: &[(u32, u32, u32, f32)], connected: bool) -> Value {
    let name = |r: u32| lay.regions.get(r as usize).cloned().unwrap_or_else(|| r.to_string());
    let mut by: std::collections::BTreeMap<(u32, u32), (std::collections::BTreeSet<u32>, f32, f64)> = Default::default();
    for &(v, a, b, w) in lost.iter().filter(|l| l.3 >= 0.01) {
        let e = by.entry((a, b)).or_default();
        e.0.insert(v);
        e.1 = e.1.max(w);
        e.2 += w as f64;
    }
    let lost: Vec<Value> = by.into_iter().map(|((a, b), (vs, max, sum))| json!({
        "region": name(a), "from": name(b), "vertices": vs.len(),
        "maxShare": (max as f64 * 1e4).round() / 1e4, "meanShare": (sum / vs.len() as f64 * 1e4).round() / 1e4,
    })).collect();
    // Bones that belong to each appendage: its first bone and descendants.
    let hosts = crate::connect::hosts(lay);
    let mut beyond = vec![];
    for (j, first) in lay.joins.iter().zip(&lay.join_bones) {
        let Some(&root) = bone_index.get(first) else { continue };
        debug_assert_eq!(bones[root].name, *first);
        let mut own = vec![false; bones.len()];
        for i in 0..bones.len() {
            let mut at = Some(i);
            while let Some(k) = at { if k == root { own[i] = true; break; } at = bones[k].parent; }
        }
        let homes: std::collections::BTreeSet<u32> = lay.primitives.iter().zip(&lay.prim_region)
            .filter(|(q, _)| q.group == j.group).map(|(_, &r)| r).collect();
        let host: std::collections::BTreeSet<u32> = homes.iter().filter_map(|&h| hosts.get(h as usize).copied().flatten()).collect();
        let theirs = |r: u32| homes.contains(&r)
            || (!host.contains(&r) && homes.iter().any(|&h| graph.get(h as usize).and_then(|g| g.get(r as usize)).copied().unwrap_or(false)));
        let (mut count, mut max) = (0usize, 0f32);
        let mut on: std::collections::BTreeSet<u32> = Default::default();
        for v in 0..positions.len() / 3 {
            if theirs(region[v]) { continue; }
            let p = &positions[3 * v..3 * v + 3];
            // Positions are grounded; the joins are in layout space.
            let t = (p[0] as f64 - j.root[0]) * j.axis[0] + (p[1] as f64 - ground - j.root[1]) * j.axis[1] + (p[2] as f64 - j.root[2]) * j.axis[2];
            if t <= j.reach + j.k { continue; }
            let w: f32 = (0..4).filter(|&k| own.get(skin_index[4 * v + k] as usize).copied().unwrap_or(false))
                .map(|k| skin_weight[4 * v + k]).sum();
            if w >= 0.05 { count += 1; max = max.max(w); on.insert(region[v]); }
        }
        if count > 0 {
            beyond.push(json!({"bone": first, "regions": on.into_iter().map(name).collect::<Vec<_>>(),
                "vertices": count, "maxWeight": (max as f64 * 1e4).round() / 1e4}));
        }
    }
    json!({"mode": if connected { "connected" } else { "proximity" }, "pruned": connected, "lost": lost, "beyondRoot": beyond})
}
