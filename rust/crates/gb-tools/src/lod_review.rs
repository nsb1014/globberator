//! Optional review of the actual exported surfaces, never a rebuild or gate.
use anyhow::{bail, ensure, Context, Result};
use gb_core::math::*;
use gb_render::{scene::GlbAsset, Camera, Image, Options, Scene, contact_sheet, raster::render_orthographic};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, path::Path};

pub struct Review<'a> {
    pub glb: &'a Path,
    pub reference: Option<&'a Path>,
    pub levels: Option<Vec<usize>>,
    pub targets: Option<Vec<usize>>,
    pub clip: Option<&'a str>,
    pub times: Option<Vec<f64>>,
    pub views: Vec<String>,
    pub size: (usize, usize),
    pub out: &'a Path,
}

fn load(path: &Path) -> Result<GlbAsset> {
    crate::render::read_glb_asset(path)
}
fn meta(g: &GlbAsset) -> &Value { &g.glb.json["scenes"][0]["extras"]["globberator"] }

// GlbAsset gathers generated separate objects back onto their tagged tiers,
// but otherwise enumerates every mesh node. A foreign multi-object file is
// not an LOD hierarchy and choosing its first node is not a complete reference.
fn hierarchy(g: &GlbAsset, role: &str, path: &Path) -> Result<&'static str> {
    let nodes = g.mesh_nodes();
    ensure!(!nodes.is_empty(), "{role} GLB has no mesh nodes");
    if nodes.len() == 1 { return Ok("singleMesh"); }
    let refuse = || -> anyhow::Error { gb_core::diagnostic::Diagnostic::error("lod.ambiguousHierarchy",role,path.display().to_string(),format!("{role} GLB has {} mesh nodes without a recognized Globberator LOD hierarchy; a single mesh or recognized LOD hierarchy is required",nodes.len()),Some(json!(nodes.len())),json!({"anyOf":[{"const":1},{"recognizedLodHierarchy":true}]})).into() };
    if let Some(lods) = meta(g).get("lods") {
        let lods = lods.as_array().ok_or_else(refuse)?;
        if !(meta(g)["format"] == "globberator.asset" && lods.len() == nodes.len() &&
            lods.iter().zip(&nodes).all(|(l,(_,name))| !name.is_empty() && l["name"] == *name) &&
            nodes.iter().map(|(_,name)|name).collect::<BTreeSet<_>>().len() == nodes.len()) {
            return Err(gb_core::diagnostic::Diagnostic::error("lod.inconsistentHierarchy",role,path.display().to_string(),format!("{role} GLB has inconsistent Globberator LOD metadata and mesh-node order: {} metadata entries, {} mesh nodes",lods.len(),nodes.len()),Some(json!({"metadataCount":lods.len(),"meshCount":nodes.len(),"metadataNames":lods.iter().map(|l|&l["name"]).collect::<Vec<_>>() })),json!({"metadataCount":nodes.len(),"metadataNames":nodes.iter().map(|(_,name)|name).collect::<Vec<_>>(),"format":"globberator.asset"})).into());
        }
        return Ok("globberatorMetadata");
    }
    let prefix = nodes[0].1.strip_suffix("_LOD0").filter(|s| !s.is_empty()).ok_or_else(refuse)?;
    if g.glb.json["asset"]["generator"] == "globberator" &&
        nodes.iter().enumerate().all(|(i,(_,name))| *name == format!("{prefix}_LOD{i}")) {
        Ok("globberatorSequentialNames")
    } else { Err(refuse()) }
}


/// Named region vertex entries only when actually identified by exported
/// metadata. Missing labels never mean that a region was removed.
struct Counts {
    vertices: usize,
    triangles: usize,
    named: BTreeMap<String, usize>,
    unknown: usize,
    complete: bool,
}
fn counts(g: &GlbAsset, lod: usize, scene: &Scene) -> Result<Counts> {
    let nodes = g.mesh_nodes();
    let (node, _) = nodes.get(lod).context("no such LOD")?;
    let j = &g.glb.json;
    let mesh = &j["meshes"][j["nodes"][*node]["mesh"].as_u64().context("missing mesh")? as usize];
    let primitives = mesh["primitives"].as_array().context("missing mesh primitives")?;
    ensure!(primitives.len() == scene.meshes.len(), "mesh primitive count changed during review");
    let names = meta(g)["regions"].as_array().filter(|a| {
        let mut seen = BTreeSet::new();
        !a.is_empty() && a.iter().all(|n| n.as_str().is_some_and(|s| !s.is_empty() && seen.insert(s)))
    });
    let mut c = Counts { vertices: 0, triangles: 0, named: BTreeMap::new(), unknown: 0, complete: names.is_some() };
    for (p, m) in primitives.iter().zip(&scene.meshes) {
        ensure!(p["mode"].as_u64().unwrap_or(4) == 4, "LOD{lod} contains non-triangle primitives");
        ensure!(m.positions.len() % 3 == 0 && m.indices.len() % 3 == 0, "invalid triangle geometry at LOD{lod}");
        let n = m.positions.len() / 3;
        ensure!(m.indices.iter().all(|&i| (i as usize) < n), "invalid triangle index at LOD{lod}");
        ensure!(m.positions.iter().all(|p| p.is_finite()), "non-finite LOD{lod} positions");
        c.vertices += n;
        c.triangles += m.indices.len() / 3;
        if let (Some(names), Some(a)) = (names, p["attributes"]["_REGION"].as_u64()) {
            let values = g.glb.read(a as usize)?.0;
            if values.len() == n {
                for v in values {
                    match (v.is_finite() && v >= 0. && v.fract() == 0. && v < names.len() as f64)
                        .then(|| names[v as usize].as_str()).flatten() {
                        Some(name) => *c.named.entry(name.to_owned()).or_default() += 1,
                        None => { c.unknown += 1; c.complete = false; }
                    }
                }
                continue;
            }
        }
        c.unknown += n;
        c.complete = false;
    }
    ensure!(c.triangles > 0, "LOD{lod} has no triangles");
    Ok(c)
}
fn count_report(c: &Counts, base: &Counts, level: usize, requested: Option<usize>, node: &str) -> Value {
    let lost = if c.complete && base.complete {
        Some(base.named.keys().filter(|r| !c.named.contains_key(*r)).cloned().collect::<Vec<_>>())
    } else { None };
    json!({"lod":level, "node":node, "triangles":c.triangles, "vertices":c.vertices, "requestedTriangles":requested,
        "regionVertexCounts":if c.named.is_empty() && !c.complete { Value::Null } else { json!(c.named) },
        "unknownRegionVertices":c.unknown, "regionMetadataComplete":c.complete, "missingNamedRegions":lost})
}

/// Compare skin-joint names and sampled world transforms before accepting a
/// separately nominated reference. Static unskinned inputs are explicitly
/// assumed co-registered; the tool never independently aligns them.
fn skin_names(g: &GlbAsset) -> Result<BTreeSet<String>> {
    let j = &g.glb.json;
    let (n, _) = g.mesh_nodes().first().cloned().context("reference has no mesh")?;
    let Some(s) = j["nodes"][n]["skin"].as_u64() else { return Ok(BTreeSet::new()) };
    let joints = j["skins"][s as usize]["joints"].as_array().context("missing skin joints")?;
    let mut names = BTreeSet::new();
    for i in joints {
        let name = j["nodes"][i.as_u64().context("invalid skin joint")? as usize]["name"].as_str().context("reference skin joint has no name")?;
        ensure!(!name.is_empty() && names.insert(name.to_string()) &&
            j["nodes"].as_array().is_some_and(|nodes|nodes.iter().filter(|n| n["name"]==name).count()==1),
            "skin joints need unique names to compare an external reference");
    }
    Ok(names)
}

fn compatible(g: &GlbAsset, r: &GlbAsset, clip: Option<&str>, times: &[f64]) -> Result<Value> {
    let scales = (recorded_scale(g),recorded_scale(r));
    if let (Some(a), Some(b)) = scales {
        ensure!((a-b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.), "reference uses a different recorded scale");
    }
    let names = skin_names(g)?;
    let other_names = skin_names(r)?;
    let matched = if clip.is_none() && (names.is_empty() || other_names.is_empty()) {
        // An explicitly aligned static dense file need not carry a skin.
        BTreeSet::new()
    } else {
        ensure!(names == other_names, "reference has different named skin joints");
        names
    };
    if let Some(c) = clip {
        let a = g.animation_duration(c).context("unknown clip")?;
        let b = r.animation_duration(c).context("reference does not have the selected clip")?;
        ensure!((a-b).abs() < 1e-5, "reference clip has a different duration");
        ensure!(!matched.is_empty(), "posed external comparison needs matching named skin joints");
    }
    for (c, t) in std::iter::once((None, 0.)).chain(times.iter().map(|&t| (clip,t))) {
        let a = g.joint_transforms(c,t)?;
        let b = r.joint_transforms(c,t)?;
        for name in &matched {
            let a = a.iter().find(|j| j.name == *name).context("missing joint transform")?;
            let b = b.iter().find(|j| j.name == *name).context("missing reference joint transform")?;
            let position_delta=len(sub(a.position,b.position));
            let basis_delta=[0,1,2].map(|k|len(sub(a.basis[k],b.basis[k])));
            if !(position_delta<1e-5 && basis_delta.iter().all(|&d|d<1e-5)) {
                return Err(gb_core::diagnostic::Diagnostic::error("lod.referenceJoint",name,"--reference","Reference skin joint differs from source pose",
                    Some(json!({"clip":c,"time":t,"positionDelta":position_delta,"basisDelta":basis_delta})),
                    json!({"positionDelta":{"exclusiveMaximum":1e-5},"basisDelta":{"items":{"exclusiveMaximum":1e-5}}})).into());
            }
        }
    }
    Ok(json!({"assumedCoRegistered":true,"checkedSkinJoints":matched.len(),
        "checkedRest":!matched.is_empty(),"checkedClipTimes":if clip.is_some(){times}else{&[]},
        "recordedScaleCompared":scales.0.is_some()&&scales.1.is_some()}))
}
fn recorded_scale(g: &GlbAsset) -> Option<f64> { meta(g)["metersPerUnit"].as_f64().filter(|s|s.is_finite()&&*s>0.) }

struct Bounds { lo: V3, hi: V3 }
impl Bounds {
    fn new() -> Self { Self { lo: [f64::INFINITY;3], hi: [f64::NEG_INFINITY;3] } }
    fn include(&mut self, s: &Scene) -> Result<()> {
        ensure!(s.meshes.iter().all(|m| m.positions.iter().all(|p| p.is_finite())), "non-finite export geometry");
        let (lo, hi) = s.bounds();
        ensure!(lo.iter().chain(&hi).all(|p| p.is_finite()), "empty scene bounds");
        for k in 0..3 { self.lo[k] = self.lo[k].min(lo[k]); self.hi[k] = self.hi[k].max(hi[k]); }
        Ok(())
    }
    fn frame(&self, view: &str, w: usize, h: usize) -> Result<(Camera, f64, f64, [f64;2])> {
        let dims = sub(self.hi,self.lo);
        let center = lerp3(self.lo,self.hi,0.5);
        let (horizontal, vertical, dir) = match view {
            "side" => (dims[2],dims[1],[1.,0.,0.]),
            "front" => (dims[0],dims[1],[0.,0.,1.]),
            "top" => (dims[0],dims[2],[0.,1.,0.]),
            _ => bail!(gb_core::diagnostic::Diagnostic::error("lod.reviewView","lod review","--views","unsupported view",Some(json!(view)),json!({"enum":["side","front","top"]}))),
        };
        let height = (vertical.max(horizontal*h as f64/w as f64)*1.12).max(1e-6);
        let dist = len(dims).max(1e-6)*2.;
        let cam = Camera { eye:add(center,scale(dir,dist)), target:center, fov_deg:30., near:dist*0.001, far:dist*3. };
        let px = h as f64/height;
        let p = crate::silhouette::projection(view)?(center);
        let origin = [w as f64*0.5 - p[0]*px,h as f64*0.5 - p[1]*px];
        Ok((cam,height,px,origin))
    }
}

fn difference(base: &[bool], other: &[bool], w: usize, h: usize) -> (Value, Image) {
    let mut pic = Image::new(w,h,[245,244,240]);
    let (mut shared,mut missing,mut excess) = (0usize,0usize,0usize);
    for (i, (&a,&b)) in base.iter().zip(other).enumerate() {
        pic.px[i] = match (a,b) {
            (true,true) => { shared+=1; [110,110,110] }
            (true,false) => { missing+=1; [210,55,49] }
            (false,true) => { excess+=1; [42,105,195] }
            (false,false) => pic.px[i],
        };
    }
    (json!({"baselinePixels":shared+missing,"levelPixels":shared+excess,"sharedPixels":shared,
        "missingPixels":missing,"excessPixels":excess,"differentPixels":missing+excess}),pic)
}

pub fn review(a: Review<'_>) -> Result<Value> {
    let (w,h) = a.size;
    ensure!((128..=1200).contains(&w) && (128..=1200).contains(&h), "--size must be 128..1200 pixels per axis");
    ensure!(!a.views.is_empty(), gb_core::diagnostic::Diagnostic::error("lod.reviewView","lod review","--views","empty view list",Some(json!(a.views)),json!({"type":"array","minItems":1,"items":{"enum":["side","front","top"]}})));
    for view in &a.views {
        ensure!(matches!(view.as_str(),"side"|"front"|"top"),gb_core::diagnostic::Diagnostic::error("lod.reviewView","lod review","--views","unsupported view",Some(json!(view)),json!({"enum":["side","front","top"]})));
    }
    ensure!(a.views.iter().collect::<BTreeSet<_>>().len() == a.views.len(), "duplicate view");
    let g = load(a.glb)?;
    let provenance = hierarchy(&g,"source",a.glb)?;
    let nodes = g.mesh_nodes();
    let mut levels = a.levels.unwrap_or_else(|| (0..nodes.len()).collect());
    ensure!(!levels.is_empty() && levels.iter().all(|l| *l < nodes.len()), "--levels must name actual LOD indices 0..{}", nodes.len()-1);
    ensure!(levels.iter().collect::<BTreeSet<_>>().len() == levels.len(), "duplicate LOD index");
    let r = a.reference.map(load).transpose()?;
    let reference_provenance = r.as_ref().zip(a.reference).map(|(r,path)|hierarchy(r,"reference",path)).transpose()?.unwrap_or(provenance);
    if r.is_none() && !levels.contains(&0) { levels.insert(0,0); }
    ensure!(levels.len() <= 8, "select at most 8 detail levels");
    if let Some(t) = &a.targets {
        ensure!(t.len() == nodes.len() && t.iter().all(|x| *x > 0), "--targets must give one positive triangle target per exported LOD, in index order");
    }
    let duration = a.clip.map(|c| g.animation_duration(c).filter(|d| d.is_finite() && *d > 0.).with_context(|| format!("no valid clip {c}; have {:?}",g.animation_names()))).transpose()?;
    ensure!(duration.is_some() || a.times.is_none(), "--times needs --clip NAME");
    let times = a.times.unwrap_or_else(|| duration.map_or(vec![0.],|d| vec![0.,d*0.25,d*0.5,d*0.75]));
    ensure!(!times.is_empty() && times.len() <= 8 && times.iter().all(|t| t.is_finite() && *t >= 0. && *t <= duration.unwrap_or(0.)), "--times must be 1..8 finite seconds within the selected clip");
    ensure!(times.iter().enumerate().all(|(i,t)| !times[..i].contains(t)), "duplicate sample time");
    let sample_pixels=w*h*(levels.len()+usize::from(r.is_some()))*a.views.len();
    ensure!(sample_pixels <= 16_000_000 && sample_pixels*times.len() <= 96_000_000,
        "review exceeds 16M pixels per sample or 96M pixels overall; select fewer levels, times, views or a smaller size");
    let base_g = r.as_ref().unwrap_or(&g);
    let compatibility = r.as_ref().map(|r|compatible(&g,r,a.clip,&times)).transpose()?;
    // The first common-framing pass also reads the actual mesh counts;
    // topology is constant across a GLB's sampled skin/morph animation.
    // Keep only a single scene in memory, never re-evaluate for each view.
    let mut bounds = Bounds::new();
    let mut tier_counts = vec![];
    let mut external_counts = None;
    for (ti,&t) in times.iter().enumerate() {
        for &l in &levels {
            let scene=g.scene(l,a.clip,t,false)?;
            bounds.include(&scene)?;
            if ti==0 { tier_counts.push(counts(&g,l,&scene)?); }
        }
        if let Some(r) = &r {
            let scene=r.scene(0,a.clip,t,false)?;
            bounds.include(&scene)?;
            if ti==0 { external_counts=Some(counts(r,0,&scene)?); }
        }
    }
    let base_counts=match external_counts.as_ref() {
        Some(c)=>c, None=> &tier_counts[levels.iter().position(|&l|l==0).context("missing LOD0 baseline")?],
    };
    let tiers: Vec<_> = levels.iter().zip(&tier_counts).map(|(&l,c)|count_report(c,base_counts,l,a.targets.as_ref().map(|t|t[l]),&nodes[l].1)).collect();
    let frames = a.views.iter().map(|v| bounds.frame(v,w,h)).collect::<Result<Vec<_>>>()?;
    gb_core::file_access::create_dir_all(a.out)?;
    let opts = Options { width:w,height:h,supersample:1,ground:false,shadows:false,..Default::default() };
    let mut samples = vec![];
    // A single tier's geometry at a time; retain only masks and picture
    // tiles for the selected views of one sample. No accumulation of poses.
    let labelled = |pic: Image| {
        let mut tile = Image::new(w,h+24,[245,244,240]);
        tile.blit(&pic,0,24);
        tile
    };
    for (ti,&t) in times.iter().enumerate() {
        let base_scene = base_g.scene(0,a.clip,t,true)?;
        let mut tiles: Vec<Vec<(String,Image)>> = a.views.iter().map(|_|vec![]).collect();
        let mut diffs: Vec<Vec<Value>> = a.views.iter().map(|_|vec![]).collect();
        let subject=crate::reference::coverage_subject(&base_scene)?;
        let masks = a.views.iter().zip(&frames).map(|(view,(_,_,px,origin))| {
            crate::reference::coverage_mask(&subject,view,*px,*origin,w,h)
        }).collect::<Result<Vec<_>>>()?;
        drop(subject);
        let baseline_pictures: Vec<_> = frames.iter().map(|(cam,height,_,_)| render_orthographic(&base_scene.meshes,cam,&opts,*height)).collect();
        drop(base_scene);
        if r.is_some() {
            for ((ts,mask),pic) in tiles.iter_mut().zip(&masks).zip(&baseline_pictures) {
                let (_,overlay) = difference(mask,mask,w,h);
                ts.push(("REFERENCE LOD0".into(),labelled(pic.clone())));
                ts.push(("REFERENCE MASK".into(),labelled(overlay)));
            }
        }
        for (&l,report) in levels.iter().zip(&tiers) {
            let scene = if r.is_none() && l==0 { None } else { Some(g.scene(l,a.clip,t,true)?) };
            let subject=scene.as_ref().map(crate::reference::coverage_subject).transpose()?;
            for (vi,view) in a.views.iter().enumerate() {
                let (cam,height,px,origin) = &frames[vi];
                let m = match &subject { Some(s) => crate::reference::coverage_mask(s,view,*px,*origin,w,h)?, None => masks[vi].clone() };
                let pic = match &scene { Some(s) => render_orthographic(&s.meshes,cam,&opts,*height), None => baseline_pictures[vi].clone() };
                let (d,overlay) = difference(&masks[vi],&m,w,h);
                let label=if w>=240{format!("LOD{l} / {} TRIS",report["triangles"])}else{format!("LOD{l}")};
                tiles[vi].push((label,labelled(pic)));
                tiles[vi].push((format!("LOD{l} DIFF"),labelled(overlay)));
                diffs[vi].push(json!({"lod":l,"silhouette":d}));
            }
        }
        for (vi,view) in a.views.iter().enumerate() {
            let file = a.out.join(format!("sample_{ti:02}_{view}.png"));
            contact_sheet(&tiles[vi],2,Some(&format!("{view} / {t:.3}s / RED MISSING, BLUE EXCESS")))?.save(&file)?;
            samples.push(json!({"view":view,"timeSeconds":t,"sheet":file,"comparisons":diffs[vi]}));
        }
    }
    let cameras: Vec<_> = a.views.iter().zip(&frames).map(|(v,(c,h,px,origin))|json!({"view":v,"eye":c.eye,"target":c.target,"orthographicHeight":h,"pixelsPerGlbUnit":px,"origin":origin})).collect();
    let report = json!({
        "report":a.out.join("lod_review.json"),"source":a.glb,"sourceLodProvenance":provenance,"sourceMetersPerUnit":recorded_scale(&g),"baseline":{"kind":if r.is_some() {"explicitReferenceGlbLod0"} else {"exportLod0"},"path":a.reference.unwrap_or(a.glb),"lod":0,"lodProvenance":reference_provenance,
            "triangles":base_counts.triangles,"vertices":base_counts.vertices,"requestedTriangles":if r.is_some(){None}else{a.targets.as_ref().map(|t|t[0])},"metersPerUnit":recorded_scale(base_g),"compatibility":compatibility,
            "regionVertexCounts":if base_counts.named.is_empty()&&!base_counts.complete {Value::Null} else {json!(base_counts.named)},
            "regionMetadataComplete":base_counts.complete,"unknownRegionVertices":base_counts.unknown},
        "clip":a.clip,"timesSeconds":times,"size":[w,h],"commonBounds":{"min":bounds.lo,"max":bounds.hi},"cameras":cameras,
        "levels":tiers,"targetsSource":a.targets.as_ref().map(|_|"explicit --targets"),
        "samples":samples,"notes":["Actual GLB skinned and morphed geometry; no rebuild or gate.","Vertex counts are exported primitive entries, including splits, not welded vertices.","Missing region names are reported only with complete exported label metadata.","Masks measure projected triangle coverage, not texture, lighting, hidden detail, skin correspondence or a quality score.","No dense baseline is assumed: absent an explicit reference, LOD0 is the baseline. Separate reference LOD0 is assumed co-registered; matching sampled skin transforms are checked when available.","A sole mesh is index 0, not evidence of an LOD hierarchy. Multi-mesh inputs need recognizable generated LOD metadata or sequential generated LOD names."]});
    gb_core::file_access::write(a.out.join("lod_review.json"),crate::jsfmt::pretty(&report)+"\n")?;
    Ok(report)
}
