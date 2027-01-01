//! Selected visual metrics on the very same indexed skin as the review
//! picture. No attachment, groundedness, or quality verdict is inferred.
use crate::{render::Source, show::Measurement};
use anyhow::{ensure, Result};
use gb_core::math::*;
use gb_render::{RenderMesh, Scene};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

fn mesh_valid(m: &RenderMesh) -> Result<()> {
    ensure!(m.positions.len() % 3 == 0 && m.indices.len() % 3 == 0,
        "review mesh does not contain complete vertices and triangles");
    ensure!(m.indices.iter().all(|&i| (i as usize) < m.positions.len() / 3),
        "review triangle references a missing vertex");
    ensure!(m.positions.iter().all(|x| x.is_finite()),
        "review mesh contains a non-finite coordinate");
    Ok(())
}

fn vertex(m: &RenderMesh, i: u32) -> [f32; 3] {
    let k = 3 * i as usize;
    [m.positions[k], m.positions[k + 1], m.positions[k + 2]]
}

fn key(p: [f32; 3]) -> [u32; 3] {
    // +0 and -0 denote the same position.
    p.map(|v| if v == 0. { 0 } else { v.to_bits() })
}

fn area(m: &RenderMesh, tri: &[u32]) -> f64 {
    let [a, b, c] = [0, 1, 2].map(|i| vertex(m, tri[i]).map(f64::from));
    len(cross(sub(b, a), sub(c, a))) * 0.5
}

fn unit(src: &Source) -> &'static str {
    match src { Source::Asset { .. } => "recipe units", Source::Glb { .. } => "m" }
}

fn scene_parts(src: &Source, scene: &Scene) -> Result<Vec<(usize, usize, String)>> {
    let names = match src {
        Source::Asset { asset, .. } => {
            ensure!(scene.meshes.len() == 1 &&
                scene.meshes[0].indices == asset.indices &&
                scene.meshes[0].positions.len() == asset.positions.len(),
                "review scene does not match the assembled indexed skin");
            vec![(0, 0, asset.name.clone())]
        }
        Source::Glb { glb, lod, .. } => glb.review_mesh_parts(*lod)?,
    };
    ensure!(scene.meshes.len() == names.len(), "review mesh labels do not match the selected scene");
    Ok(names)
}

/// Names for the actual triangle, not guessed from a nearby joint. Exported
/// region information is optional: without it, preserve the actual mesh name
/// and triangle index rather than assume anatomical attribution.
fn peak_names(src: &Source, scene: &Scene, names: &[(usize, usize, String)],
    peak: (usize, usize)) -> Result<(String, Vec<String>)> {
    let (mi, fi) = peak;
    let m = &scene.meshes[mi];
    let tri = &m.indices[3 * fi..3 * fi + 3];
    let (node, primitive, mut name) = names[mi].clone();
    let mut parts = BTreeSet::new();
    match src {
        Source::Asset { asset, .. } => {
            if asset.region.len() == m.positions.len() / 3 {
                for &v in tri {
                    if let Some(region) = asset.regions.get(asset.region[v as usize] as usize) {
                        parts.insert(region.clone());
                    }
                }
            }
        }
        Source::Glb { glb, .. } => {
            let doc = &glb.glb.json;
            let prim = doc["nodes"][node]["mesh"].as_u64().and_then(|mesh|
                doc["meshes"][mesh as usize]["primitives"].get(primitive));
            if let Some(prim) = prim {
                if let Some(object) = prim["extras"]["globberator"]["object"].as_str()
                    .filter(|s| !s.is_empty()) {
                    name = format!("{name}/{object}");
                    parts.insert(object.to_owned());
                }
                let scene_i = doc["scene"].as_u64().unwrap_or(0) as usize;
                let regions = &doc["scenes"][scene_i]["extras"]["globberator"]["regions"];
                // Native ordered vertex attributes match the review primitive.
                // Foreign flat-normal rendering may split corners; avoid
                // assigning source regions there from an unrelated index.
                let native = doc["asset"]["generator"] == "globberator" ||
                    doc["scenes"].as_array().into_iter().flatten().any(|s| s["extras"]["globberator"].is_object()) ||
                    doc["nodes"].as_array().into_iter().flatten().any(|n| n["extras"]["globberator"]["lod"].is_u64());
                if native && regions.is_array() {
                    if let Some(at) = prim["attributes"]["_REGION"].as_u64() {
                        let (r, width) = glb.glb.read(at as usize)?;
                        if width == 1 && r.len() == m.positions.len() / 3 {
                            for &v in tri {
                                let id = r[v as usize];
                                if id.is_finite() && id >= 0. && id.fract() == 0. {
                                    if let Some(region) = regions.get(id as usize).and_then(Value::as_str) {
                                        parts.insert(region.to_owned());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if name.is_empty() { name = format!("mesh {mi}"); }
    let parts: Vec<_> = parts.into_iter().collect();
    let face_name = if parts.is_empty() { name } else { parts.join(", ") };
    Ok((format!("{face_name}, mesh {mi}, face {fi}"), parts))
}

/// Exact source attribution for another visual metric's selected triangle.
pub(crate) fn review_peak_names(src: &Source, scene: &Scene, peak: (usize, usize))
    -> Result<(String, Vec<String>)> {
    peak_names(src, scene, &scene_parts(src, scene)?, peak)
}

struct FloorReading {
    values: Vec<Vec<Option<f64>>>,
    peak: Option<(usize, usize)>,
    deepest: f64,
    faces: usize,
    vertices: usize,
    unmeasured: usize,
}

/// A planar triangular surface is linear in y; its deepest point is one of
/// its indexed vertices. Duplicated UV corners do not inflate distinct-point
/// counts. The face colors show its maximum depth (not clipped polygon area).
fn floor_reading(scene: &Scene) -> Result<FloorReading> {
    let mut r = FloorReading {
        values: Vec::with_capacity(scene.meshes.len()), peak: None, deepest: 0.,
        faces: 0, vertices: 0, unmeasured: 0,
    };
    let mut below = HashSet::new();
    for (mi, m) in scene.meshes.iter().enumerate() {
        mesh_valid(m)?;
        let mut values = Vec::with_capacity(m.indices.len() / 3);
        for (fi, tri) in m.indices.chunks_exact(3).enumerate() {
            // This triangle draws no area, so it supplies no visible evidence.
            if area(m, tri) == 0. {
                r.unmeasured += 1;
                values.push(None);
                continue;
            }
            let mut depth = 0_f64;
            for &v in tri {
                let p = vertex(m, v);
                if p[1] < 0. {
                    below.insert(key(p));
                    depth = depth.max(-f64::from(p[1]));
                }
            }
            if depth > 0. { r.faces += 1; }
            if depth > r.deepest {
                r.deepest = depth;
                r.peak = Some((mi, fi));
            }
            values.push(Some(depth));
        }
        r.values.push(values);
    }
    r.vertices = below.len();
    Ok(r)
}

pub(crate) fn floor(src: &Source, _rest: &Scene, posed: &Scene, _clip: Option<&str>,
    _t: f64, between: Option<(&str, &str)>) -> Result<Measurement> {
    ensure!(between.is_none(), "--between selects part pairs only for --show overlap");
    let names = scene_parts(src, posed)?;
    let r = floor_reading(posed)?;
    let total: usize = r.values.iter().map(Vec::len).sum();
    let mut summary = json!({
        "planeY": 0, "frame": "rendered world coordinates; y=0, not a declared contact plane",
        "units": unit(src), "deepest": r.deepest, "belowPlaneFaces": r.faces,
        "belowPlaneVertices": r.vertices, "measuredFaces": total - r.unmeasured,
        "unmeasuredFaces": r.unmeasured,
        "scope": "all indexed nonzero-area triangles in selected rendered skin; scenery excluded, no sliding/contact or groundedness inferred",
        "faceMetric": "maximum penetration depth at the triangle's corners"
    });
    if let Some(peak) = r.peak {
        let (name, parts) = peak_names(src, posed, &names, peak)?;
        summary["peakName"] = json!(name);
        summary["peakParts"] = json!(parts);
    }
    Ok(Measurement { values: r.values, priority: r.deepest, peak: r.peak,
        summary, units: unit(src).to_owned(), cover: None })
}

struct Dsu {
    parent: Vec<usize>,
    size: Vec<usize>,
}
impl Dsu {
    fn new() -> Self { Self { parent: vec![], size: vec![] } }
    fn add(&mut self) -> usize {
        let i = self.parent.len();
        self.parent.push(i);
        self.size.push(1);
        i
    }
    fn find(&mut self, i: usize) -> usize {
        let mut r = i;
        while self.parent[r] != r { r = self.parent[r]; }
        let mut j = i;
        while self.parent[j] != j {
            let k = self.parent[j];
            self.parent[j] = r;
            j = k;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (mut a, mut b) = (self.find(a), self.find(b));
        if a == b { return; }
        if self.size[a] < self.size[b] { std::mem::swap(&mut a, &mut b); }
        self.parent[b] = a;
        self.size[a] += self.size[b];
    }
}

struct Component {
    group: usize,
    faces: usize,
    representative: (usize, usize),
    area: f64,
}

struct PiecesReading {
    values: Vec<Vec<Option<f64>>>,
    components: Vec<Component>,
}

/// Weld the rest mesh's positional seams within the same source object or
/// mesh node, not between independently placed objects. Build components by
/// indexed triangles only: no unused vertex can create an island. Color the
/// identical face topology in the selected pose; motion does not change IDs.
fn connected_pieces(rest: &Scene, posed: &Scene, groups: &[Vec<usize>]) -> Result<PiecesReading> {
    ensure!(rest.meshes.len() == posed.meshes.len() && groups.len() == rest.meshes.len(),
        "rest and posed review mesh counts differ");
    let mut weld: HashMap<(usize, [u32; 3]), usize> = HashMap::new();
    let mut dsu = Dsu::new();
    let mut faces = Vec::with_capacity(rest.meshes.len());
    for (mi, (r, p)) in rest.meshes.iter().zip(&posed.meshes).enumerate() {
        mesh_valid(r)?;
        mesh_valid(p)?;
        ensure!(r.positions.len() == p.positions.len() && r.indices == p.indices,
            "rest and posed review topology differs at mesh {mi}");
        ensure!(groups[mi].len() == r.indices.len() / 3, "source group count differs at mesh {mi}");
        let mut row = Vec::with_capacity(r.indices.len() / 3);
        for (fi, tri) in r.indices.chunks_exact(3).enumerate() {
            let group = groups[mi][fi];
            let mut id = [0; 3];
            for (k, &v) in tri.iter().enumerate() {
                id[k] = *weld.entry((group, key(vertex(r, v)))).or_insert_with(|| dsu.add());
            }
            dsu.union(id[0], id[1]);
            dsu.union(id[0], id[2]);
            row.push(id[0]);
        }
        faces.push(row);
    }
    // IDs are determined by first face in render order, independent of hash
    // iteration order or which representative the union-find chose.
    let mut numbers = HashMap::new();
    let mut components: Vec<Component> = vec![];
    let mut values = Vec::with_capacity(faces.len());
    for (mi, row) in faces.iter().enumerate() {
        let m = &posed.meshes[mi];
        let mut result = Vec::with_capacity(row.len());
        for (fi, &id) in row.iter().enumerate() {
            let root = dsu.find(id);
            let n = *numbers.entry(root).or_insert_with(|| {
                let n = components.len();
                components.push(Component { group: groups[mi][fi], faces: 0, representative: (mi, fi), area: -1. });
                n
            });
            let c = &mut components[n];
            let a = area(m, &m.indices[3 * fi..3 * fi + 3]);
            c.faces += 1;
            if a > c.area { c.area = a; c.representative = (mi, fi); }
            result.push(Some((n + 1) as f64));
        }
        values.push(result);
    }
    Ok(PiecesReading { values, components })
}

fn source_groups(src: &Source, rest: &Scene, names: &[(usize, usize, String)])
    -> Result<(Vec<Vec<usize>>, Vec<String>)> {
    match src {
        Source::Asset { asset, .. } => {
            if !asset.layout.objects.is_empty() {
                ensure!(asset.region.len() == asset.positions.len() / 3 &&
                    asset.region.iter().all(|&r| (r as usize) < asset.regions.len()),
                    "source region data does not match the assembled skin");
            }
            let groups = crate::objects::review_face_owners(asset).into_iter().map(|o| o.map_or(0, |i| i + 1)).collect();
            let labels = std::iter::once(asset.name.clone())
                .chain(asset.layout.objects.iter().map(|o| o.name.clone())).collect();
            Ok((vec![groups], labels))
        }
        Source::Glb { glb, .. } => {
            let doc = &glb.glb.json;
            // Primitives of one node may be only material splits; grouped
            // native object primitives remain independent even after gather.
            let mut groups = HashMap::new();
            let mut labels = vec![];
            let mut rows = vec![];
            for (m, (node, primitive, name)) in rest.meshes.iter().zip(names) {
                let object = doc["nodes"][*node]["mesh"].as_u64()
                    .and_then(|id| doc["meshes"][id as usize]["primitives"].get(*primitive))
                    .and_then(|p| p["extras"]["globberator"]["object"].as_str())
                    .filter(|s| !s.is_empty()).unwrap_or("");
                let g = *groups.entry((*node, object)).or_insert_with(|| {
                    let i = labels.len();
                    labels.push(if object.is_empty() { name.clone() } else { format!("{name}/{object}") });
                    i
                });
                rows.push(vec![g; m.indices.len() / 3]);
            }
            Ok((rows, labels))
        }
    }
}

/// Exact one-based rest-welded face component IDs, shared by pieces review
/// and overlap close-up masks. Groups preserve independently placed objects.
pub(crate) fn rest_component_ids(src:&Source,rest:&Scene)->Result<Vec<Vec<usize>>> {
    let names=scene_parts(src,rest)?;
    let (groups,_)=source_groups(src,rest,&names)?;
    component_ids_for_groups(rest,&groups)
}
pub(crate) fn component_ids_for_groups(rest:&Scene,groups:&[Vec<usize>])->Result<Vec<Vec<usize>>> {
    let r=connected_pieces(rest,rest,groups)?;
    Ok(r.values.into_iter().map(|row|row.into_iter().map(|v|
        v.expect("connected pieces assigns every indexed face") as usize).collect()).collect())
}

pub(crate) fn pieces(src: &Source, rest: &Scene, posed: &Scene, _clip: Option<&str>,
    _t: f64, between: Option<(&str, &str)>) -> Result<Measurement> {
    ensure!(between.is_none(), "--between selects part pairs only for --show overlap");
    let names = scene_parts(src, rest)?;
    let (groups, group_names) = source_groups(src, rest, &names)?;
    let r = connected_pieces(rest, posed, &groups)?;
    let count = r.components.len();
    // An illustrative close-up of the smallest visible component; no
    // implication that it should connect to the largest one.
    let peak_id = r.components.iter().enumerate().filter(|(_, c)| c.area > 0.)
        .min_by_key(|(i, c)| (c.faces, *i)).map(|(i, _)| i);
    let peak = peak_id.map(|i| r.components[i].representative);
    let total: usize = r.values.iter().map(Vec::len).sum();
    const ROWS: usize = 24;
    let rows: Vec<_> = r.components.iter().enumerate().take(ROWS).map(|(i, c)| {
        json!({"id":i + 1, "source":group_names[c.group], "triangles":c.faces,
            "representativeMesh":c.representative.0, "representativeFace":c.representative.1})
    }).collect();
    let mut summary = json!({
        "components": count, "measuredFaces": total, "unmeasuredFaces": 0,
        "componentRows": rows, "componentRowsOmitted": count.saturating_sub(ROWS),
        "scope": "indexed triangle components after exact positional seam weld at rest within the same source object or mesh node, colored in selected pose; scenery and unused vertices excluded",
        "componentIds": "one-based, first face in render order; labels may differ with LOD",
        "limitations": "connectivity, not contact or attachment intent; independent pieces are permitted; degenerate indexed faces may not be visible"
    });
    if let (Some(id), Some(peak)) = (peak_id, peak) {
        let (name, parts) = peak_names(src, posed, &names, peak)?;
        summary["peakName"] = json!(format!("component {}: {name}", id + 1));
        summary["peakParts"] = json!(parts);
        summary["peakComponent"] = json!(id + 1);
    }
    Ok(Measurement { values:r.values, priority:count as f64, peak,
        summary, units:"component ID".into(), cover:None })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_near_strip_fixture_is_three_independent_components_in_either_order() {
        // Former detached-distance grade treated near strips differently
        // depending on whether a chain reached the body. Preserve the exact
        // geometry and verify the factual connectivity, not the retired grade.
        for strips in [
            [[0.,1.,0.],[0.9,1.5,0.005],[1.4,2.,0.01]],
            [[0.,1.,0.],[1.4,2.,0.01],[0.9,1.5,0.005]],
            [[0.,1.,0.],[1.2,1.6,0.],[1.5,2.,0.005]]
        ] {
            let positions:Vec<f32>=strips.iter().enumerate().flat_map(|(i,&[a,b,y])|{
                let z=if i==0{0.2}else{0.1};let m=(a+b)/2.;
                if i==0{vec![a,y,-z,m,y,-z,b,y,-z,a,y,z,m,y,z,b,y,z]}
                else{vec![a,y,-z,b,y,-z,a,y,z,b,y,z]}
            }).collect();
            let mut indices=vec![0,3,1,1,3,4,1,4,2,2,4,5];
            for i in 1..strips.len() as u32{let k=6+4*(i-1);indices.extend([k,k+2,k+1,k+1,k+2,k+3]);}
            let scene=Scene{meshes:vec![RenderMesh{positions,indices,..Default::default()}],joints:vec![]};
            let r=connected_pieces(&scene,&scene,&[vec![0;8]]).unwrap();
            assert_eq!(r.components.len(),3);
            assert_eq!(r.values[0],vec![Some(1.),Some(1.),Some(1.),Some(1.),Some(2.),Some(2.),Some(3.),Some(3.)]);
        }
    }
    fn mesh(points: &[[f32; 3]], indices: &[u32]) -> RenderMesh {
        RenderMesh { positions: points.iter().flatten().copied().collect(),
            indices: indices.to_vec(), ..Default::default() }
    }
    fn scene(meshes: Vec<RenderMesh>) -> Scene { Scene { meshes, joints: vec![] } }

    #[test]
    fn floor_witness_is_on_drawn_triangle_not_unused_vertex() {
        let s = scene(vec![mesh(&[[0.,-0.125,0.], [1.,0.1,0.], [0.,0.1,1.],
            [0.,-0.125,0.], [-1.,0.1,0.], [0.,0.1,-1.], [0.,-100.,0.]],
            &[0,1,2,3,4,5])]);
        let r = floor_reading(&s).unwrap();
        assert_eq!(r.peak, Some((0,0)));
        assert_eq!(r.deepest, 0.125);
        assert_eq!(r.faces, 2);
        assert_eq!(r.vertices, 1);
        assert_eq!(r.values, vec![vec![Some(0.125),Some(0.125)]]);
        let no = scene(vec![mesh(&[[0.,0.,0.],[1.,0.,0.],[0.,0.,1.]], &[0,1,2])]);
        let r = floor_reading(&no).unwrap();
        assert_eq!(r.peak, None);
        assert_eq!(r.values, vec![vec![Some(0.)]]);
    }

    #[test]
    fn uv_seam_welds_across_materials_but_unused_vertex_and_separate_object_do_not() {
        let a = mesh(&[[0.,0.,0.],[1.,0.,0.],[0.,0.,1.],[90.,90.,90.]], &[0,1,2]);
        let b = mesh(&[[1.,-0.,0.],[1.,0.,1.],[0.,0.,1.]], &[0,1,2]);
        let c = mesh(&[[2.,0.,0.],[3.,0.,0.],[2.,0.,1.]], &[0,1,2]);
        let s = scene(vec![a, b, c]);
        let r = connected_pieces(&s, &s, &[vec![0],vec![0],vec![0]]).unwrap();
        assert_eq!(r.components.len(), 2);
        assert_eq!(r.values, vec![vec![Some(1.)],vec![Some(1.)],vec![Some(2.)]]);
        let r = connected_pieces(&s, &s, &[vec![0],vec![1],vec![0]]).unwrap();
        assert_eq!(r.components.len(), 3);
        assert_eq!(r.values, vec![vec![Some(1.)],vec![Some(2.)],vec![Some(3.)]]);
    }

    #[test]
    fn piece_ids_follow_exact_topology_not_pose_proximity() {
        let a = mesh(&[[0.,0.,0.],[1.,0.,0.],[0.,0.,1.]], &[0,1,2]);
        let b = mesh(&[[0.,2.,0.],[1.,2.,0.],[0.,2.,1.]], &[0,1,2]);
        let rest = scene(vec![a.clone(), b]);
        let posed = scene(vec![a.clone(), a]);
        let r = connected_pieces(&rest, &posed, &[vec![0],vec![0]]).unwrap();
        assert_eq!(r.values, vec![vec![Some(1.)],vec![Some(2.)]]);
    }
}
