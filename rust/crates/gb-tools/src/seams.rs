//! Measure edges crossing dominant skin regions on the serialized mesh.
//! This is a deformation diagnostic, not a claim that every mount is welded.
use anyhow::{ensure, Context, Result};
use gb_render::scene::{GlbAsset, Scene};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Region {
    edges: Vec<(usize, usize, f64)>,
    peak: Option<(f64, Value)>,
    rest_length: f64,
    worst_mean: f64,
}
pub(crate) struct Seams {
    regions: BTreeMap<(usize, String, String), Region>,
    samples: usize,
    skipped: usize,
}

fn distance(pos: &[f32], a: usize, b: usize) -> f64 {
    (0..3)
        .map(|k| (f64::from(pos[3 * a + k]) - f64::from(pos[3 * b + k])).powi(2))
        .sum::<f64>()
        .sqrt()
}

impl Seams {
    pub fn new(glb: &GlbAsset, rest: &Scene) -> Result<Self> {
        let mut seams = Self {
            regions: BTreeMap::new(),
            samples: 0,
            skipped: 0,
        };
        let doc = &glb.glb.json;
        let node = &doc["nodes"][glb.mesh_nodes().first().context("missing mesh")?.0];
        let Some(skin) = node["skin"].as_u64() else {
            return Ok(seams);
        };
        let names = doc["skins"][skin as usize]["joints"]
            .as_array()
            .context("missing joints")?
            .iter()
            .map(|j| {
                let index = j.as_u64().context("invalid joint")? as usize;
                Ok(doc["nodes"][index]["name"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("node_{index}")))
            })
            .collect::<Result<Vec<_>>>()?;
        let mesh = &doc["meshes"][node["mesh"].as_u64().context("missing mesh")? as usize];
        for (part, m) in rest.meshes.iter().enumerate() {
            let attrs = &mesh["primitives"][part]["attributes"];
            let (Some(j), Some(w)) = (attrs["JOINTS_0"].as_u64(), attrs["WEIGHTS_0"].as_u64())
            else {
                continue;
            };
            let (indices, ji) = glb.glb.read(j as usize)?;
            let (weights, wi) = glb.glb.read(w as usize)?;
            ensure!(
                ji == 4
                    && wi == 4
                    && weights.len() == indices.len()
                    && weights.len() * 3 == m.positions.len() * 4,
                "invalid skin arrays"
            );
            let owners = weights
                .chunks_exact(4)
                .enumerate()
                .map(|(v, ws)| {
                    let k = (0..4).max_by(|&a, &b| ws[a].total_cmp(&ws[b])).unwrap();
                    let owner = indices[4 * v + k] as usize;
                    ensure!(owner < names.len(), "missing skin joint");
                    Ok(owner)
                })
                .collect::<Result<Vec<_>>>()?;
            seams.add_mesh(part, &m.positions, &m.indices, &owners, &names)?;
        }
        Ok(seams)
    }

    fn add_mesh(
        &mut self,
        part: usize,
        positions: &[f32],
        indices: &[u32],
        owners: &[usize],
        names: &[String],
    ) -> Result<()> {
        let mut seen = BTreeSet::new();
        for tri in indices.chunks_exact(3) {
            for i in 0..3 {
                let (a, b) = (tri[i] as usize, tri[(i + 1) % 3] as usize);
                ensure!(a < owners.len() && b < owners.len(), "invalid seam index");
                if owners[a] == owners[b] {
                    continue;
                }
                let (a, b) = if owners[a] < owners[b] {
                    (a, b)
                } else {
                    (b, a)
                };
                if !seen.insert((a, b)) {
                    continue;
                }
                let rest = distance(positions, a, b);
                if rest <= 1e-9 {
                    self.skipped += 1;
                    continue;
                }
                let key = (part, names[owners[a]].clone(), names[owners[b]].clone());
                let region = self.regions.entry(key).or_default();
                region.edges.push((a, b, rest));
                region.rest_length += rest;
            }
        }
        Ok(())
    }

    pub fn observe(&mut self, scene: &Scene, time: f64) -> Result<()> {
        for ((part, _, _), region) in &mut self.regions {
            let positions = &scene.meshes[*part].positions;
            let mut change = 0.;
            for &(a, b, rest) in &region.edges {
                let length = distance(positions, a, b);
                ensure!(length.is_finite(), "nonfinite edge at {time}s");
                let delta = (length - rest).abs();
                change += delta;
                // Rank by absolute displacement so a nearly coincident edge
                // does not dominate the review on the basis of its ratio.
                if region.peak.as_ref().is_none_or(|(d, _)| delta > *d) {
                    region.peak = Some((
                        delta,
                        json!({"edge":[a,b],"time":time,"sample":self.samples,
                        "restLengthM":rest,"posedLengthM":length,"changeM":length-rest,"lengthRatio":length/rest}),
                    ));
                }
            }
            region.worst_mean = region.worst_mean.max(change / region.rest_length);
        }
        self.samples += 1;
        Ok(())
    }

    pub fn report(self) -> Value {
        let rows=self.regions.into_iter().map(|((part,a,b),region)|json!({
            "primitive":part,"bones":[a,b],"edges":region.edges.len(),"peak":region.peak.map(|p|p.1),
            "maxLengthWeightedAbsoluteStrain":region.worst_mean
        })).collect::<Vec<_>>();
        json!({"lod":0,"samples":self.samples,"source":"dominant skin weights","reference":null,
            "blocking":false,"skippedZeroLengthEdges":self.skipped,"regions":rows})
    }
}

#[test]
fn detects_local_stretch_but_ignores_rigid_travel_and_duplicate_edges() {
    let mut s = Seams {
        regions: BTreeMap::new(),
        samples: 0,
        skipped: 0,
    };
    let mut mesh = gb_render::raster::RenderMesh::default();
    mesh.positions = vec![0., 0., 0., 1., 0., 0., 0., 1., 0.];
    s.add_mesh(
        0,
        &mesh.positions,
        &[0, 1, 2, 2, 1, 0],
        &[0, 1, 0],
        &["body".into(), "fin".into()],
    )
    .unwrap();
    let mut scene = Scene {
        meshes: vec![mesh],
        joints: vec![],
    };
    for x in &mut scene.meshes[0].positions {
        *x += 3.;
    }
    s.observe(&scene, 0.).unwrap();
    assert_eq!(s.regions.values().next().unwrap().worst_mean, 0.);
    scene.meshes[0].positions[3] += 1.;
    s.observe(&scene, 0.25).unwrap();
    let report = s.report();
    let r = &report["regions"][0];
    assert_eq!(r["edges"], 2);
    assert_eq!(r["peak"]["time"], 0.25);
    assert_eq!(r["peak"]["lengthRatio"], 2.);
    assert_eq!(r["bones"], json!(["body", "fin"]));
}
