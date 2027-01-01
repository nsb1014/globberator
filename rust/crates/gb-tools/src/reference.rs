//! Reference comparison: a manifest of reference views, a calibration locked
//! once per run, and per-candidate masks, contours, landmarks, regions and
//! findings in the orthographic frame of `silhouette::projection`.
//! See globberator help reference compare.
use anyhow::{bail, ensure, Context, Result};
use gb_core::math::*;
use gb_render::Image;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

pub const MANIFEST_FORMAT: &str = "globberator.references";
pub const LOCK_FORMAT: &str = "globberator.referenceLock";

// ---------------------------------------------------------------- manifest

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub brief: Option<String>,
    #[serde(default)]
    pub design: Design,
    #[serde(default)]
    pub sources: Vec<SourceSpec>,
}

/// What the user approved in words: proportions checked on the rig and the
/// assumptions behind them. A text-only project has only this.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Design {
    #[serde(default)]
    pub proportions: BTreeMap<String, Target>,
    #[serde(default)]
    pub assumptions: Vec<String>,
    /// Bounds a proposal may not leave, by recipe JSON pointer.
    #[serde(default)]
    pub limits: BTreeMap<String, [f64; 2]>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub target: f64,
    pub tolerance: f64,
    #[serde(default)]
    pub required: bool,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SourceSpec {
    pub id: String,
    /// design: drawn or approved by the user; generated: a generated view;
    /// proxy: an anatomical stand-in (a related animal, a skeleton plate).
    pub role: String,
    #[serde(default)]
    pub approved: bool,
    pub provenance: String,
    pub confidence: String,
    #[serde(default)]
    pub image: Option<PathBuf>,
    pub camera: CameraSpec,
    #[serde(default = "rest")]
    pub pose: Value,
    /// [left, top, right, bottom]: only this part of the image is compared.
    #[serde(default)]
    pub crop: Option<[f64; 4]>,
    #[serde(default)]
    pub calibration: Option<Calibration>,
    #[serde(default)]
    pub mask: Option<MaskSpec>,
    /// Areas the comparison skips: occluders, props, captions.
    #[serde(default)]
    pub ignore: Vec<Area>,
    #[serde(default)]
    pub regions: Option<RegionMap>,
    #[serde(default)]
    pub landmarks: BTreeMap<String, Landmark>,
    /// Never used to fit: a view that only checks.
    #[serde(default)]
    pub holdout: bool,
    #[serde(default)]
    pub checks: Vec<DesignCheck>,
    #[serde(default)]
    pub note: Option<String>,
}

fn rest() -> Value { json!("rest") }
fn yes() -> bool { true }

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CameraSpec {
    pub view: String,
    #[serde(default = "ortho")]
    pub projection: String,
    #[serde(default)]
    pub flip_x: bool,
}
fn ortho() -> String { "orthographic".into() }

/// Pixels per unit and the pixel the world origin projects to. Without it,
/// anchor landmarks fit both.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    pub scale: f64,
    pub origin: [f64; 2],
    /// The span, in units, that contour distances are divided by.
    #[serde(default)]
    pub span: Option<f64>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct MaskSpec {
    pub mode: String,
    #[serde(default)]
    pub threshold: Option<u8>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Area {
    #[serde(default)]
    pub rect: Option<[f64; 4]>,
    #[serde(default)]
    pub polygon: Option<Vec<[f64; 2]>>,
    #[serde(default)]
    pub note: Option<String>,
}

/// A label image the size of the reference: each label's colour marks the
/// pixels of the named engine regions.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct RegionMap {
    pub image: PathBuf,
    pub labels: BTreeMap<String, Label>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub color: [u8; 3],
    pub regions: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Landmark {
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    #[serde(default)]
    pub model: Option<ModelRef>,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub anchor: bool,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ModelRef {
    #[serde(default)]
    pub bone: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub point: Option<[f64; 3]>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct DesignCheck {
    pub name: String,
    /// iou (min), contourP95 (max, of the span), landmark (max, of the span),
    /// regionIou (min).
    pub metric: String,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub landmark: Option<String>,
    #[serde(default = "yes")]
    pub required: bool,
}

const MANIFEST_EXAMPLE: &str = r#"{"format":"globberator.references","version":1,"sources":[{"id":"side","role":"design","approved":false,"provenance":"artist sketch","confidence":"design","image":"side.png","camera":{"view":"side"},"calibration":{"scale":200,"origin":[320,240]}}]}"#;

const MANIFEST_SCHEMA: &str = r#"Reference manifest (strict objects; paths relative to manifest folder).
format = "globberator.references", version = 1 required. brief optional string; design optional object; sources optional array (default []). Text-only design is valid.
design: proportions map measurement name -> {target:number,tolerance:number,required?:bool=false}; abs(actual-target)<=tolerance passes; unknown/unmeasured ratio unevaluated. assumptions optional string array. limits map recipe JSON Pointer -> [min,max] number bounds for proposals.
sources[]: id (unique nonempty string), role (design/generated/proxy), approved (bool default false; only design may be true), provenance (nonempty text), confidence (measured/estimated/design), camera (required object, see calibration). image optional PNG. pose defaults "rest"; other poses unscored. crop optional [left,top,right,bottom] pixels. mask optional {mode,threshold?}, alpha/dark/light, threshold byte default 128; omitted alpha if any alpha<128 else dark. Alpha needs transparency. Ignore outside crop and ignore[] zones.
ignore[]: exactly one of rect:[left,top,right,bottom] or polygon:[[x,y],...] (>=3 points), optional note. All are pixel coordinates.
regions optional {image,labels}; image PNG same dimensions as source, labels map NAME->{color:[r,g,b] bytes,regions:[exact engine region names,...]}. Pixel matches first label within 8 per RGB channel.
landmarks optional map NAME->{at?:[x,y],model?:{bone|region|point},visible?:bool=true,anchor?:bool=false}. See calibration for details.
holdout optional bool=false excludes source from proposal fit, still compares it. checks optional array (see checks). note optional string.
Example:"#;

const CALIBRATION_SCHEMA: &str = r#"Source camera and calibration/landmarks fields:
camera required {view, projection?, flipX?}, view side/front/top. projection default "orthographic"; other projections are unscored, not estimated. flipX default false. Screen right/down axes: side [-Z,-Y], front [X,-Y], top [X,Z], then invert right if flipX.
calibration optional {scale,origin,span?}: scale finite positive pixels per recipe unit; origin [px,py] world origin in full image; span optional reference distance in recipe units, used to normalize errors. pixel = projected*scale+origin. Source crop and ignores use original image coordinates.
landmarks map NAME -> {at?:[px,py],model?:{bone:string OR region:string OR point:[x,y,z]},visible?:bool=true,anchor?:bool=false}. model must specify exactly one: exact bone rest point, centroid of vertices in exact region, or explicit recipe-unit point. anchor=true requires at and model. Invisible, ignored/out-of-crop or missing model points aren't anchor evidence.
Without explicit calibration, need >=2 usable distinct projected anchor points. Fit a single positive scale and translation by least squares; never fit rotation, mirror, perspective or nonuniform scaling. Nonpositive fit is unevaluated; coincident projected anchors error. Span uses explicit span*scale, else max distance between anchors, else subject's projected image width. Allowed RMS residual max(2 px,2% spanPx); beyond it unscored. Explicit calibration without usable anchors is unverified.
Locks use assembled recipe units; exported GLB must record metersPerUnit for conversion. Only rest orthographic references with image and calibrated transform are scored. No refitting per candidate."#;

const CHECKS_SCHEMA: &str = r#"sources[].checks[] strict object: name (unique in source), metric, min OR max, optional region, landmark, required (bool default true).
iou: min (foreground intersection/union fraction); regionIou: min plus region naming one label in source.regions. contourP95: max (95th percentile contour distance / locked span). landmark: max plus landmark naming a source landmark (distance / span). Other metrics refused; iou/regionIou take only min, contourP95/landmark only max. No threshold is guessed.
Required source checks are enforced only for approved design sources; generated/proxy/unapproved checks remain advisory. A declared required check with unavailable measurement is unevaluated, not passed. Design proportions use a separately declared required flag (default false).
Example: {"name":"outline","metric":"iou","min":0.85,"required":true}"#;

/// Commands that read the strict manifest or its derived lock.
pub(crate) fn file_help(command: &str) -> Vec<(&'static str, String)> {
    match command {
        "reference lock" => vec![
            ("", "MANIFEST.json uses format globberator.references, version 1; optional brief, design and sources. Lock on recipe (--recipe) or GLB (--glb, recorded recipe scale); the generated globberator.referenceLock stores a manifest hash, source transforms/status/span and lockId. It is not an authored recipe. Only rest orthographic images are scored. Sections below describe the input fields.".into()),
            ("manifest", format!("{MANIFEST_SCHEMA}\n{MANIFEST_EXAMPLE}")),
            ("calibration", CALIBRATION_SCHEMA.into()),
            ("checks", CHECKS_SCHEMA.into()),
        ],
        "reference compare" => vec![("", "--lock LOCK.json is generated by reference lock (manifest and calibration frozen), not a recipe or image spec. Changed manifest/images or edited calibration are rejected. --against COMPARISON.json must have the same manifestSha256 and lockId. Units must match; otherwise unscored. See help reference lock manifest, help reference lock calibration and help reference lock checks for input fields.".into())],
        "reference propose" => vec![("", r#"--spec SEARCH.json uses the same variables/objectives/rounds grammar as help optimize. Reference objectives use metric "reference" and name "lock.json#SOURCE" (this run copies the supplied lock); only calibrated, non-holdout source IDs allowed. If no reference objective, adds all calibrated non-holdout sources. Without spec, uses up to six distinct suggested variables from the baseline comparison and --rounds or 2. Variable min/max must stay inside matching design.limits JSON Pointer bounds from the manifest. No held-out source is used to fit; compares candidate with old version on all sources. See help reference lock manifest for the source fields."#.into())],
        _ => vec![],
    }
}

/// Read and check a manifest. Returns it, its folder and a digest of the
/// manifest and every file it names, so a lock can refuse changed references.
pub fn load_manifest(path: &Path) -> Result<(Manifest, PathBuf, String)> {
    let bytes = gb_core::file_access::read_data(path).with_context(|| format!("reading reference manifest {}", path.display()))?;
    let m: Manifest = serde_json::from_slice(&bytes).context("invalid reference manifest")?;
    ensure!(m.format == MANIFEST_FORMAT && m.version == 1, "expected format {MANIFEST_FORMAT:?} version 1");
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut h = Sha256::new();
    h.update(&bytes);
    let mut ids = std::collections::BTreeSet::new();
    for s in &m.sources {
        let at = format!("source {:?}", s.id);
        ensure!(!s.id.trim().is_empty() && ids.insert(s.id.clone()), "empty or duplicate source id {:?}", s.id);
        ensure!(matches!(s.role.as_str(), "design" | "generated" | "proxy"), "{at}: role is design, generated or proxy");
        ensure!(!s.approved || s.role == "design", "{at}: only a design source can be approved");
        ensure!(matches!(s.confidence.as_str(), "measured" | "estimated" | "design"), "{at}: confidence is measured, estimated or design");
        ensure!(!s.provenance.trim().is_empty(), "{at}: say where the image came from in provenance");
        crate::silhouette::projection(&s.camera.view).with_context(|| at.clone())?;
        if let Some(c) = &s.calibration { ensure!(c.scale > 0.0 && c.scale.is_finite(), "{at}: calibration scale must be positive"); }
        if let Some(mk) = &s.mask { ensure!(matches!(mk.mode.as_str(), "alpha" | "dark" | "light"), "{at}: mask.mode is alpha, dark or light"); }
        for a in &s.ignore {
            ensure!(a.rect.is_some() != a.polygon.is_some(), "{at}: each ignore area is a rect or a polygon");
            if let Some(p) = &a.polygon { ensure!(p.len() >= 3, "{at}: an ignore polygon needs three points"); }
        }
        for (n, l) in &s.landmarks {
            if let Some(mr) = &l.model {
                let k = [mr.bone.is_some(), mr.region.is_some(), mr.point.is_some()].iter().filter(|x| **x).count();
                ensure!(k == 1, "{at}: landmark {n} model names one of bone, region or point");
            }
            ensure!(!l.anchor || (l.at.is_some() && l.model.is_some()), "{at}: anchor {n} needs at and model");
        }
        let mut names = std::collections::BTreeSet::new();
        for c in &s.checks {
            ensure!(names.insert(c.name.clone()), "{at}: duplicate check {}", c.name);
            match c.metric.as_str() {
                "iou" | "regionIou" => ensure!(c.min.is_some() && c.max.is_none(), "{at}: {} takes min", c.name),
                "contourP95" | "landmark" => ensure!(c.max.is_some() && c.min.is_none(), "{at}: {} takes max", c.name),
                other => bail!("{at}: check metric {other:?} is iou, contourP95, landmark or regionIou"),
            }
            ensure!(c.metric != "regionIou" || s.regions.as_ref().is_some_and(|r| c.region.as_ref().is_some_and(|n| r.labels.contains_key(n))),
                "{at}: {} names a label of the source's regions", c.name);
            ensure!(c.metric != "landmark" || c.landmark.as_ref().is_some_and(|n| s.landmarks.contains_key(n)), "{at}: {} names a landmark", c.name);
        }
        for f in s.image.iter().chain(s.regions.as_ref().map(|r| &r.image)) {
            let p = dir.join(f);
            if let Ok(b) = gb_core::file_access::read_data(&p) { h.update(f.to_string_lossy().as_bytes()); h.update(&b); }
        }
    }
    Ok((m, dir, hex(&h.finalize())))
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

// ---------------------------------------------------------------- subject

/// The geometry compared: a recipe build at rest or an exported GLB's LOD.
pub struct Subject {
    pub label: String,
    pub lod: String,
    pub positions: Vec<V3>,
    pub indices: Vec<u32>,
    pub region: Vec<u32>,
    pub regions: Vec<String>,
    pub bones: Vec<(String, V3, Option<usize>)>,
    /// The vertex's strongest bone, when weights are known.
    pub dominant: Option<Vec<u16>>,
    /// The clay voxel, when known: differences under half a voxel are
    /// remeshing, not shape.
    pub voxel: Option<f64>,
    /// The space the geometry is in: `recipe` units as a recipe build lays
    /// it out, or `unknown`. Locks and comparisons are in recipe units.
    pub units: Value,
}

impl Subject {
    pub fn from_asset(a: &gb_rig::Asset, label: &str) -> Self {
        let n = a.vertex_count();
        let dominant = (a.skin_index.len() == 4 * n).then(|| (0..n).map(|v| {
            let k = (0..4).max_by(|&x, &y| a.skin_weight[4 * v + x].total_cmp(&a.skin_weight[4 * v + y])).unwrap();
            a.skin_index[4 * v + k]
        }).collect());
        Subject {
            label: label.into(), lod: "rest".into(),
            positions: a.positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect(),
            indices: a.indices.clone(), region: a.region.clone(), regions: a.regions.clone(),
            bones: a.bones.iter().map(|b| (b.name.clone(), b.rest, b.parent)).collect(), dominant,
            voxel: a.report["voxel"].as_f64(),
            units: json!({"space": "recipe"}),
        }
    }

    /// LOD `lod` of a GLB at rest, with its `_REGION` attribute.
    pub fn from_glb(path: &Path, lod: usize) -> Result<Self> {
        let glb=crate::render::read_glb_asset(path)?;
        let scene = glb.scene(lod, None, 0.0, false)?;
        let j = &glb.glb.json;
        let names: Vec<String> = j["scenes"][0]["extras"]["globberator"]["regions"].as_array()
            .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
        let (node, _) = *glb.mesh_nodes().get(lod).context("no such LOD")?;
        let mesh = &j["meshes"][j["nodes"][node]["mesh"].as_u64().context("mesh node")? as usize];
        let mut s = Subject { label: path.display().to_string(), lod: format!("LOD{lod}"), positions: vec![], indices: vec![], region: vec![],
            regions: names, bones: scene.joints.iter().map(|(n, p)| (n.clone(), *p, None)).collect(), dominant: None,
            voxel: None, units: Value::Null };
        for (m, prim) in scene.meshes.iter().zip(mesh["primitives"].as_array().into_iter().flatten()) {
            let base = s.positions.len() as u32;
            s.positions.extend(m.positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]));
            s.indices.extend(m.indices.iter().map(|i| i + base));
            let n = m.positions.len() / 3;
            match prim["attributes"]["_REGION"].as_u64() {
                Some(acc) => s.region.extend(glb.glb.read(acc as usize)?.0.iter().map(|r| r.round() as u32)),
                None => s.region.extend(std::iter::repeat_n(u32::MAX, n)),
            }
        }
        ensure!(!s.indices.is_empty(), "GLB LOD{lod} has no triangles");
        // An export is in metres, scaled from recipe units by the metersPerUnit
        // it records. Mesh and joints go back to recipe units together; an
        // export that records no scale stays in unknown units.
        let meta = &j["scenes"][0]["extras"]["globberator"];
        match meta["metersPerUnit"].as_f64().filter(|m| m.is_finite() && *m > 0.0) {
            Some(mpu) => {
                s.voxel = meta["clayVoxelM"].as_f64().map(|v| v / mpu);
                for p in &mut s.positions { *p = [p[0] / mpu, p[1] / mpu, p[2] / mpu]; }
                for b in &mut s.bones { b.1 = [b.1[0] / mpu, b.1[1] / mpu, b.1[2] / mpu]; }
                s.units = json!({"space": "recipe", "convertedFrom": meta["units"].as_str().unwrap_or("meters"), "metersPerUnit": mpu, "scaleSource": meta["scaleSource"]});
            }
            None => s.units = json!({"space": "unknown", "reason": "the GLB records no metersPerUnit, so its units cannot be matched to the lock"}),
        }
        Ok(s)
    }

    fn region_name(&self, r: u32) -> String { self.regions.get(r as usize).cloned().unwrap_or_else(|| "unknown".into()) }

    /// A bone's rest position, a region's vertex centroid or a fixed point.
    pub fn model_point(&self, m: &ModelRef) -> Option<V3> {
        if let Some(p) = m.point { return Some(p); }
        if let Some(b) = &m.bone { return self.bones.iter().find(|x| &x.0 == b).map(|x| x.1); }
        let name = m.region.as_ref()?;
        let r = self.regions.iter().position(|x| x == name)? as u32;
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        for (p, _) in self.positions.iter().zip(&self.region).filter(|(_, x)| **x == r) { sum = add(sum, *p); n += 1.0; }
        (n > 0.0).then(|| scale(sum, 1.0 / n))
    }
}

// ---------------------------------------------------------------- projection

/// Screen right and down for a view (as `silhouette::projection`), each as
/// (world axis, sign), and the world axis pointing at the viewer.
/// The screen axes (world axis, sign) and the viewing axis of a view.
type ViewAxes = ([(usize, f64); 2], (usize, f64));

fn axes(view: &str) -> Result<ViewAxes> {
    Ok(match view {
        "side" => ([(2, -1.0), (1, -1.0)], (0, 1.0)),
        "front" => ([(0, 1.0), (1, -1.0)], (2, 1.0)),
        "top" => ([(0, 1.0), (2, 1.0)], (1, 1.0)),
        _ => bail!("view must be front, side or top"),
    })
}
const AXIS: [&str; 3] = ["x", "y", "z"];

/// World to pixels: px = scale * flip * right + origin[0], py = scale * down + origin[1].
#[derive(Clone, Copy, Debug)]
pub struct Transform { pub view: [(usize, f64); 2], pub depth: (usize, f64), pub flip: f64, pub scale: f64, pub origin: [f64; 2] }

impl Transform {
    fn new(view: &str, flip_x: bool, scale: f64, origin: [f64; 2]) -> Result<Self> {
        let (v, d) = axes(view)?;
        Ok(Transform { view: v, depth: d, flip: if flip_x { -1.0 } else { 1.0 }, scale, origin })
    }
    fn screen(&self, p: V3) -> [f64; 2] { [self.flip * self.view[0].1 * p[self.view[0].0], self.view[1].1 * p[self.view[1].0]] }
    fn pixel(&self, p: V3) -> [f64; 2] { let s = self.screen(p); [self.scale * s[0] + self.origin[0], self.scale * s[1] + self.origin[1]] }
    fn depth(&self, p: V3) -> f64 { self.depth.1 * p[self.depth.0] }
    /// A pixel offset as world offsets on the two screen axes.
    fn world_delta(&self, d: [f64; 2]) -> BTreeMap<&'static str, f64> {
        let mut m = BTreeMap::new();
        m.insert(AXIS[self.view[0].0], r4(d[0] / self.scale * self.flip * self.view[0].1));
        m.insert(AXIS[self.view[1].0], r4(d[1] / self.scale * self.view[1].1));
        m
    }
    fn json(&self) -> Value {
        json!({"projection": "orthographic", "right": format!("{}{}", if self.flip * self.view[0].1 < 0.0 { "-" } else { "+" }, AXIS[self.view[0].0]),
            "down": format!("{}{}", if self.view[1].1 < 0.0 { "-" } else { "+" }, AXIS[self.view[1].0]),
            "scale": self.scale, "origin": self.origin, "flipX": self.flip < 0.0})
    }
}

/// Where a world point lands in a reference image with this calibration.
pub fn project_pixel(view: &str, flip_x: bool, scale: f64, origin: [f64; 2], p: V3) -> Result<[f64; 2]> {
    Ok(Transform::new(view, flip_x, scale, origin)?.pixel(p))
}

fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }

/// A depth-tested orthographic raster of the subject on the image's grid:
/// the nearest region and triangle at each pixel centre, or -1.
struct Raster { w: usize, h: usize, region: Vec<i32>, tri: Vec<i32> }

fn rasterize(s: &Subject, t: &Transform, w: usize, h: usize) -> Raster {
    let mut r = Raster { w, h, region: vec![-1; w * h], tri: vec![-1; w * h] };
    let mut depth = vec![f64::NEG_INFINITY; w * h];
    let px: Vec<[f64; 2]> = s.positions.iter().map(|p| t.pixel(*p)).collect();
    let dz: Vec<f64> = s.positions.iter().map(|p| t.depth(*p)).collect();
    for (ti, tri) in s.indices.chunks_exact(3).enumerate() {
        let [a, b, c] = [0, 1, 2].map(|k| tri[k] as usize);
        let (pa, pb, pc) = (px[a], px[b], px[c]);
        let area = (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pb[1] - pa[1]) * (pc[0] - pa[0]);
        if area.abs() < 1e-12 { continue; }
        let x0 = pa[0].min(pb[0]).min(pc[0]).floor().max(0.0) as usize;
        let y0 = pa[1].min(pb[1]).min(pc[1]).floor().max(0.0) as usize;
        let x1 = (pa[0].max(pb[0]).max(pc[0]).ceil() as i64).min(w as i64 - 1);
        let y1 = (pa[1].max(pb[1]).max(pc[1]).ceil() as i64).min(h as i64 - 1);
        if x1 < 0 || y1 < 0 { continue; }
        for y in y0..=y1 as usize {
            for x in x0..=x1 as usize {
                let p = [x as f64 + 0.5, y as f64 + 0.5];
                let e = |u: [f64; 2], v: [f64; 2]| (v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0]);
                let (w0, w1, w2) = (e(pb, pc) / area, e(pc, pa) / area, e(pa, pb) / area);
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
                let d = w0 * dz[a] + w1 * dz[b] + w2 * dz[c];
                let i = y * w + x;
                if d > depth[i] {
                    depth[i] = d;
                    r.region[i] = s.region[a] as i32;
                    r.tri[i] = ti as i32;
                }
            }
        }
    }
    r
}

/// Geometry coverage on an explicitly shared orthographic pixel grid.
/// The same triangle rasterizer used by reference comparisons; no colour,
/// lighting or threshold is used to infer the silhouette.
pub(crate) fn coverage_subject(scene: &gb_render::Scene) -> Result<Subject> {
    let mut subject = Subject { label: String::new(), lod: String::new(), positions: vec![], indices: vec![], region: vec![], regions: vec![], bones: vec![], dominant: None, voxel: None, units: Value::Null };
    for m in &scene.meshes {
        let base = u32::try_from(subject.positions.len()).context("too many vertices to rasterize")?;
        ensure!(subject.positions.len().saturating_add(m.positions.len()/3) <= u32::MAX as usize,"too many vertices to rasterize");
        subject.positions.extend(m.positions.chunks_exact(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]));
        subject.indices.extend(m.indices.iter().map(|i| i + base));
    }
    subject.region.resize(subject.positions.len(), 0);
    Ok(subject)
}
pub(crate) fn coverage_mask(subject: &Subject, view: &str, scale: f64, origin: [f64; 2], w: usize, h: usize) -> Result<Vec<bool>> {
    let t = Transform::new(view, false, scale, origin)?;
    Ok(rasterize(subject, &t, w, h).tri.into_iter().map(|i| i >= 0).collect())
}

// ---------------------------------------------------------------- reference images

struct RefImage { w: usize, h: usize, fg: Vec<bool>, ignored: Vec<bool>, mode: String, threshold: u8, labels: Option<Vec<i32>>, label_names: Vec<String> }

fn load_reference(dir: &Path, s: &SourceSpec, image: &Path) -> Result<RefImage> {
    let path = dir.join(image);
    use gb_render::png_input::{DecodedPng, PngLimits};
    let read = |p: &Path, limits: PngLimits| {
        let file = gb_core::asset_io::reader(p,gb_core::asset_io::DATA_BYTES).with_context(|| format!("reference image {}", p.display()))?;
        DecodedPng::read(std::io::BufReader::new(file), limits).with_context(|| format!("decoding reference image {}", p.display()))?.into_rgba()
    };
    let (w, h, rgba) = read(&path, PngLimits { max_pixels: Some(32 * 1024 * 1024), ..Default::default() })?;
    let has_alpha = rgba.chunks_exact(4).any(|p| p[3] < 255);
    let mode = s.mask.as_ref().map(|m| m.mode.clone()).unwrap_or_else(|| if rgba.chunks_exact(4).any(|p| p[3] < 128) { "alpha".into() } else { "dark".into() });
    ensure!(mode != "alpha" || has_alpha, "source {}: no transparency, choose mask mode dark or light", s.id);
    let threshold = s.mask.as_ref().and_then(|m| m.threshold).unwrap_or(128);
    let fg: Vec<bool> = rgba.chunks_exact(4).map(|p| {
        let gray = ((2126 * p[0] as u32 + 7152 * p[1] as u32 + 722 * p[2] as u32 + 5000) / 10000) as u8;
        match mode.as_str() { "alpha" => p[3] >= threshold, "dark" => p[3] > 0 && gray < threshold, _ => p[3] > 0 && gray >= threshold }
    }).collect();
    let mut ignored = vec![false; w * h];
    for y in 0..h {
        for x in 0..w { ignored[y * w + x] = masked(s, [x as f64 + 0.5, y as f64 + 0.5]); }
    }
    let (mut labels, mut label_names) = (None, vec![]);
    if let Some(rm) = &s.regions {
        let p = dir.join(&rm.image);
        let (_, _, l) = read(&p, PngLimits { max_pixels: Some(32 * 1024 * 1024), expected_size: Some([w, h]), ..Default::default() })
            .with_context(|| format!("source {}: region image {} must match reference dimensions {w}x{h}", s.id, p.display()))?;
        label_names = rm.labels.keys().cloned().collect();
        let colors: Vec<[u8; 3]> = rm.labels.values().map(|x| x.color).collect();
        labels = Some(l.chunks_exact(4).map(|p| colors.iter().position(|c| (0..3).all(|k| (c[k] as i32 - p[k] as i32).abs() <= 8)).map_or(-1, |i| i as i32)).collect());
    }
    Ok(RefImage { w, h, fg, ignored, mode, threshold, labels, label_names })
}

/// Outside the crop or inside a marked ignore area: not evidence for
/// calibration or for any measure.
fn masked(s: &SourceSpec, c: [f64; 2]) -> bool {
    s.crop.is_some_and(|k| c[0] < k[0] || c[1] < k[1] || c[0] > k[2] || c[1] > k[3]) || s.ignore.iter().any(|a| inside(a, c))
}

fn inside(a: &Area, p: [f64; 2]) -> bool {
    if let Some(r) = a.rect { return p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3]; }
    let poly = a.polygon.as_deref().unwrap_or(&[]);
    let mut c = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (pi, pj) = (poly[i], poly[j]);
        if (pi[1] > p[1]) != (pj[1] > p[1]) && p[0] < (pj[0] - pi[0]) * (p[1] - pi[1]) / (pj[1] - pi[1]) + pi[0] { c = !c; }
        j = i;
    }
    c
}

// ---------------------------------------------------------------- calibration and lock

/// Resolve every source's transform once, against `subject` (normally the
/// recipe the first version was kept from). Comparisons reuse it unchanged.
pub fn lock(manifest_path: &Path, subject: &Subject) -> Result<Value> {
    ensure!(subject.units["space"] == "recipe", "cannot lock on {}: {}", subject.label, subject.units["reason"].as_str().unwrap_or("its units are unknown"));
    let (m, dir, sha) = load_manifest(manifest_path)?;
    let mut sources = serde_json::Map::new();
    let mut findings = vec![];
    for s in &m.sources {
        let (mut row, f) = calibrate(&dir, s, subject)?;
        row["holdout"] = json!(s.holdout);
        findings.extend(f);
        sources.insert(s.id.clone(), row);
    }
    let manifest = gb_core::file_access::canonicalize(manifest_path).unwrap_or_else(|_| manifest_path.to_path_buf());
    let mut out = json!({"format": LOCK_FORMAT, "version": 1, "manifest": manifest, "manifestSha256": sha, "lockedOn": subject.label,
        "units": {"space": "recipe", "convention": "transforms map recipe units to pixels; an exported GLB is divided by its recorded metersPerUnit before projection", "lockedOn": subject.units},
        "sources": sources, "findings": findings});
    out["lockId"] = json!(lock_id(&out));
    Ok(out)
}

/// The identity of a lock's calibration: the references it was made from and,
/// per source, the status, transform, span, tolerance and holdout. Two locks
/// of the same images fitted on different meshes differ here, so their
/// comparisons are never set against each other.
pub fn lock_id(lock: &Value) -> String {
    let mut sources = serde_json::Map::new();
    for (id, r) in lock["sources"].as_object().into_iter().flatten() {
        sources.insert(id.clone(), json!({"status": r["status"], "code": r["code"], "transform": r["transform"], "spanPx": r["spanPx"],
            "allowedPx": r["allowedPx"], "calibration": r["calibration"], "holdout": r["holdout"]}));
    }
    // Numbers at eight significant digits: the lock is written at ten, so the
    // identity survives writing it and reading it back.
    fn canon(v: &Value) -> Value {
        match v {
            Value::Number(n) => json!(format!("{:e}", crate::jsfmt::to_precision(n.as_f64().unwrap_or(0.0), 8))),
            Value::Array(a) => Value::Array(a.iter().map(canon).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), canon(x))).collect()),
            x => x.clone(),
        }
    }
    let mut h = Sha256::new();
    let space = lock["units"]["space"].as_str().unwrap_or("recipe");
    h.update(serde_json::to_string(&canon(&json!({"manifestSha256": lock["manifestSha256"], "units": space, "sources": sources}))).unwrap_or_default().as_bytes());
    hex(&h.finalize())
}

fn unevaluated(reason: &str, code: &str) -> Value { json!({"status": "unevaluated", "code": code, "reason": reason}) }

fn calibrate(dir: &Path, s: &SourceSpec, subject: &Subject) -> Result<(Value, Vec<Value>)> {
    let finding = |code: &str, sev: &str, detail: String| json!({"code": code, "severity": sev, "source": s.id, "view": s.camera.view, "detail": detail});
    let Some(image) = &s.image else {
        return Ok((unevaluated("no image: image comparisons are not evaluated", "reference.noImage"), vec![]));
    };
    if !gb_core::file_access::exists(dir.join(image)) {
        let why = format!("image {} is missing", image.display());
        return Ok((unevaluated(&why, "reference.noImage"), vec![finding("reference.noImage", "warning", why)]));
    }
    if s.camera.projection != "orthographic" {
        let why = format!("{} camera: only orthographic views are scored", s.camera.projection);
        return Ok((unevaluated(&why, "reference.uncalibrated"), vec![finding("reference.uncalibrated", "warning", why)]));
    }
    if s.pose != json!("rest") {
        let why = format!("pose {}: only rest-pose references are scored against the rest mesh", s.pose);
        return Ok((unevaluated(&why, "reference.incompatiblePose"), vec![finding("reference.incompatiblePose", "warning", why)]));
    }
    let img = load_reference(dir, s, image)?;
    // An anchor inside an ignore area or outside the crop is not evidence:
    // the same rule the comparison applies to every other pixel.
    let ignored_anchors: Vec<&String> = s.landmarks.iter().filter(|(_, l)| l.anchor && l.visible && l.at.is_some_and(|p| masked(s, p))).map(|(n, _)| n).collect();
    let usable = |l: &Landmark| l.anchor && l.visible && !l.at.is_some_and(|p| masked(s, p));
    let anchors: Vec<(&String, [f64; 2], V3)> = s.landmarks.iter().filter(|(_, l)| usable(l))
        .filter_map(|(n, l)| Some((n, l.at?, subject.model_point(l.model.as_ref()?)?))).collect();
    let missing: Vec<&String> = s.landmarks.iter().filter(|(_, l)| usable(l)).map(|(n, _)| n)
        .filter(|n| !anchors.iter().any(|a| a.0 == *n)).collect();
    let t0 = Transform::new(&s.camera.view, s.camera.flip_x, 1.0, [0.0; 2])?;
    let (t, fitted) = match &s.calibration {
        Some(c) => (Transform::new(&s.camera.view, s.camera.flip_x, c.scale, c.origin)?, false),
        None => {
            if anchors.len() < 2 {
                let why = format!("{} anchor landmark(s) with a model point; give a calibration or at least two anchors", anchors.len());
                return Ok((unevaluated(&why, "reference.uncalibrated"), vec![finding("reference.uncalibrated", "warning", why)]));
            }
            // Least squares for one scale and an offset: px = s * screen + o.
            let n = anchors.len() as f64;
            let sc: Vec<[f64; 2]> = anchors.iter().map(|a| t0.screen(a.2)).collect();
            let ms = [0, 1].map(|k| sc.iter().map(|q| q[k]).sum::<f64>() / n);
            let mp = [0, 1].map(|k| anchors.iter().map(|a| a.1[k]).sum::<f64>() / n);
            let (mut num, mut den) = (0.0, 0.0);
            for (a, q) in anchors.iter().zip(&sc) {
                for k in 0..2 { num += (q[k] - ms[k]) * (a.1[k] - mp[k]); den += (q[k] - ms[k]).powi(2); }
            }
            ensure!(den > 0.0, "source {}: anchors project to one point", s.id);
            let sc = num / den;
            if sc <= 0.0 {
                let why = "the anchors fit only a mirrored or inverted image: check flipX and the view".to_string();
                return Ok((json!({"status": "unevaluated", "code": "reference.calibration", "reason": why}), vec![finding("reference.calibration", "error", why)]));
            }
            (Transform::new(&s.camera.view, s.camera.flip_x, sc, [mp[0] - sc * ms[0], mp[1] - sc * ms[1]])?, true)
        }
    };
    let residuals: Vec<Value> = anchors.iter().map(|a| { let p = t.pixel(a.2); json!({"name": a.0, "at": a.1, "model": [r4(p[0]), r4(p[1])], "error": r4(len2(sub2(p, a.1)))}) }).collect();
    let rms = if anchors.is_empty() { 0.0 } else { (anchors.iter().map(|a| len2(sub2(t.pixel(a.2), a.1)).powi(2)).sum::<f64>() / anchors.len() as f64).sqrt() };
    let span = match (&s.calibration, anchors.len() >= 2) {
        (Some(c), _) if c.span.is_some() => c.span.unwrap() * t.scale,
        (_, true) => anchors.iter().flat_map(|a| anchors.iter().map(move |b| len2(sub2(a.1, b.1)))).fold(0.0, f64::max),
        _ => {
            let xs: Vec<f64> = subject.positions.iter().map(|p| t.pixel(*p)[0]).collect();
            xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - xs.iter().cloned().fold(f64::INFINITY, f64::min)
        }
    };
    let allowed = (0.02 * span).max(2.0);
    let mut row = json!({"status": "calibrated", "transform": t.json(), "calibration": if fitted { "anchors" } else { "explicit" },
        "anchors": residuals, "residualPx": r4(rms), "allowedPx": r4(allowed), "spanPx": r4(span), "size": [img.w, img.h],
        "verified": anchors.len() >= 2 || (!fitted && !anchors.is_empty()), "ignoredAnchors": ignored_anchors});
    let mut f = vec![];
    if !ignored_anchors.is_empty() {
        f.push(finding("reference.anchorIgnored", "info", format!("anchors inside an ignore area or outside the crop are not used: {ignored_anchors:?}")));
    }
    if !missing.is_empty() {
        f.push(finding("reference.anchorMissing", "warning", format!("anchors without a model point on {}: {missing:?}", subject.label)));
    }
    if rms > allowed {
        let why = format!("anchor residual {:.1} px exceeds {:.1} px (2% of the {:.0} px span): the camera, view, flip or landmarks do not match a {} orthographic projection",
            rms, allowed, span, s.camera.view);
        row["status"] = json!("unevaluated");
        row["code"] = json!("reference.calibration");
        row["reason"] = json!(why);
        f.push(finding("reference.calibration", "error", why));
    } else if !row["verified"].as_bool().unwrap_or(false) {
        f.push(finding("reference.unverifiedCalibration", "info", "explicit calibration without anchor landmarks to check it".into()));
    }
    Ok((row, f))
}

fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] { [a[0] - b[0], a[1] - b[1]] }
fn len2(a: [f64; 2]) -> f64 { a[0].hypot(a[1]) }

fn transform_of(row: &Value, view: &str) -> Result<Transform> {
    let t = &row["transform"];
    let o = t["origin"].as_array().context("lock transform origin")?;
    Transform::new(view, t["flipX"].as_bool().unwrap_or(false), t["scale"].as_f64().context("lock transform scale")?,
        [o[0].as_f64().unwrap_or(0.0), o[1].as_f64().unwrap_or(0.0)])
}

// ---------------------------------------------------------------- masks and distances

/// Squared Euclidean distance to the nearest `true` cell (Felzenszwalb).
fn edt(w: usize, h: usize, site: &[bool]) -> Vec<f64> {
    const INF: f64 = 1e20;
    let mut g: Vec<f64> = site.iter().map(|&s| if s { 0.0 } else { INF }).collect();
    let line = |f: &[f64]| -> Vec<f64> {
        let n = f.len();
        let (mut v, mut z, mut d) = (vec![0usize; n], vec![0.0f64; n + 1], vec![0.0; n]);
        let mut k = 0usize;
        z[0] = f64::NEG_INFINITY; z[1] = f64::INFINITY;
        for q in 1..n {
            loop {
                let p = v[k];
                let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * q as f64 - 2.0 * p as f64);
                if s <= z[k] && k > 0 { k -= 1; continue; }
                if s <= z[k] { v[0] = q; z[0] = f64::NEG_INFINITY; z[1] = f64::INFINITY; k = 0; break; }
                k += 1; v[k] = q; z[k] = s; z[k + 1] = f64::INFINITY; break;
            }
        }
        k = 0;
        for (q, out) in d.iter_mut().enumerate() {
            while z[k + 1] < q as f64 { k += 1; }
            let p = v[k];
            *out = (q as f64 - p as f64).powi(2) + f[p];
        }
        d
    };
    for x in 0..w {
        let col: Vec<f64> = (0..h).map(|y| g[y * w + x]).collect();
        for (y, v) in line(&col).into_iter().enumerate() { g[y * w + x] = v; }
    }
    for y in 0..h {
        let row = line(&g[y * w..(y + 1) * w]);
        g[y * w..(y + 1) * w].copy_from_slice(&row);
    }
    g
}

fn boundary(w: usize, h: usize, m: &[bool]) -> Vec<bool> {
    (0..w * h).map(|i| {
        if !m[i] { return false; }
        let (x, y) = (i % w, i / w);
        x == 0 || y == 0 || x + 1 == w || y + 1 == h || !m[i - 1] || !m[i + 1] || !m[i - w] || !m[i + w]
    }).collect()
}

/// Outline pixels of `m` among the `valid` ones: a valid foreground pixel at
/// the image edge or beside a valid background pixel.
fn usable_boundary(w: usize, h: usize, m: &[bool], valid: &[bool]) -> Vec<bool> {
    (0..w * h).map(|i| {
        if !m[i] || !valid[i] { return false; }
        let (x, y) = (i % w, i / w);
        let open = |j: usize| valid[j] && !m[j];
        x == 0 || y == 0 || x + 1 == w || y + 1 == h || open(i - 1) || open(i + 1) || open(i - w) || open(i + w)
    }).collect()
}

/// Background components that do not reach the image edge: holes.
fn holes(w: usize, h: usize, m: &[bool]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; w * h];
    let mut out = vec![];
    for s in 0..w * h {
        if m[s] || seen[s] { continue; }
        let (mut comp, mut edge) = (vec![], false);
        let mut q = VecDeque::from([s]);
        seen[s] = true;
        while let Some(i) = q.pop_front() {
            comp.push(i);
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h { edge = true; }
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 { continue; }
                let j = ny as usize * w + nx as usize;
                if !m[j] && !seen[j] { seen[j] = true; q.push_back(j); }
            }
        }
        if !edge { out.push(comp); }
    }
    out
}

/// Nearest model region of every pixel (multi-source breadth-first search).
fn nearest_region(r: &Raster) -> Vec<i32> {
    let mut out = r.region.clone();
    let mut q: VecDeque<usize> = (0..out.len()).filter(|&i| out[i] >= 0).collect();
    while let Some(i) = q.pop_front() {
        let (x, y) = (i % r.w, i / r.w);
        for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
            let (nx, ny) = (x as i64 + dx, y as i64 + dy);
            if nx < 0 || ny < 0 || nx >= r.w as i64 || ny >= r.h as i64 { continue; }
            let j = ny as usize * r.w + nx as usize;
            if out[j] < 0 { out[j] = out[i]; q.push_back(j); }
        }
    }
    out
}

/// Centroid and extent (twice the standard deviation per screen axis) of pixels.
fn stats(w: usize, px: &[usize]) -> Option<([f64; 2], [f64; 2], [usize; 4])> {
    if px.is_empty() { return None; }
    let n = px.len() as f64;
    let c = [0, 1].map(|k| px.iter().map(|&i| if k == 0 { (i % w) as f64 } else { (i / w) as f64 } + 0.5).sum::<f64>() / n);
    let e = [0, 1].map(|k| 2.0 * (px.iter().map(|&i| (if k == 0 { (i % w) as f64 } else { (i / w) as f64 } + 0.5 - c[k]).powi(2)).sum::<f64>() / n).sqrt());
    let bb = [px.iter().map(|&i| i % w).min().unwrap(), px.iter().map(|&i| i / w).min().unwrap(), px.iter().map(|&i| i % w).max().unwrap(), px.iter().map(|&i| i / w).max().unwrap()];
    Some((c, e, bb))
}

/// How a model region differs from what the reference shows of it, in world
/// terms: shifted, longer or shorter, broader or narrower, per screen axis.
fn describe_change(t: &Transform, w: usize, want: &[usize], have: &[usize]) -> Value {
    let (Some((cw, ew, bw)), Some((ch, eh, bh))) = (stats(w, want), stats(w, have)) else {
        return json!({"summary": if want.is_empty() { "absent in the reference" } else { "absent on the model" }});
    };
    let shift = sub2(ch, cw);
    // Extent from the bounding box: a lost end shows as a shorter box.
    let size = [((bh[2] - bh[0]) as f64 - (bw[2] - bw[0]) as f64), ((bh[3] - bh[1]) as f64 - (bw[3] - bw[1]) as f64)];
    let mut words = vec![];
    for k in 0..2 {
        let axis_world = AXIS[t.view[k].0];
        let sign = if k == 0 { t.flip * t.view[0].1 } else { t.view[1].1 };
        let world = |px: f64| px / t.scale * sign;
        let span_ref = [(bw[2] - bw[0]) as f64, (bw[3] - bw[1]) as f64][k].max(1.0);
        let mut one_end = false;
        if size[k].abs() >= 2.0 && size[k].abs() >= 0.04 * span_ref {
            // Which end moved: compare the box edges.
            let (lo, hi) = ([bw[0], bw[1]][k] as f64 - [bh[0], bh[1]][k] as f64, [bh[2], bh[3]][k] as f64 - [bw[2], bw[3]][k] as f64);
            let end = if lo.abs() > 2.0 * hi.abs() { Some(-1.0) } else if hi.abs() > 2.0 * lo.abs() { Some(1.0) } else { None };
            let word = if size[k] > 0.0 { "longer" } else { "shorter" };
            match end {
                Some(e) => { one_end = true; words.push(format!("{word} along {axis_world} by {:.4}, at the {}{axis_world} end", world(size[k]).abs(), if e * sign > 0.0 { "+" } else { "-" })) }
                None => words.push(format!("{} along {axis_world} by {:.4}", if size[k] > 0.0 { "broader" } else { "narrower" }, world(size[k]).abs())),
            }
        }
        // A one-ended change moves the centre by half its size: not a shift.
        if !one_end && shift[k].abs() >= 1.0 && shift[k].abs() >= 0.05 * ew[k].max(eh[k]).max(1.0) {
            words.push(format!("shifted {}{axis_world} by {:.4}", if world(shift[k]) > 0.0 { "+" } else { "-" }, world(shift[k]).abs()));
        }
    }
    json!({"summary": if words.is_empty() { "same placement and size".to_string() } else { words.join("; ") },
        "shift": t.world_delta(shift), "size": t.world_delta(size)})
}

// ---------------------------------------------------------------- comparison

/// Context for owners and suggestions when the subject is a recipe build.
pub struct Owners<'a> { pub recipe: &'a gb_core::Recipe, pub asset: Option<&'a gb_rig::Asset>, pub limits: BTreeMap<String, [f64; 2]> }

pub struct CompareArgs<'a> {
    pub out: Option<&'a Path>,
    pub against: Option<&'a Value>,
    pub owners: Option<Owners<'a>>,
    /// Design proportions measured on the build the subject was exported
    /// from, and what that build was (an exported GLB has no layout to
    /// measure).
    pub measured: Option<(&'a Value, &'a str)>,
    pub reproduce: String,
}

/// Compare a subject with every locked source.
pub fn compare(lock: &Value, subject: &Subject, a: &CompareArgs) -> Result<Value> {
    ensure!(lock["format"] == LOCK_FORMAT, "not a reference lock");
    let manifest_path = PathBuf::from(lock["manifest"].as_str().context("lock manifest")?);
    let (m, dir, sha) = load_manifest(&manifest_path)?;
    ensure!(lock["manifestSha256"] == sha.as_str(),
        "the references changed since they were locked; keep the measurements fixed, or lock again with keep --references");
    let id = lock_id(lock);
    ensure!(lock.get("lockId").is_none_or(|x| x == id.as_str()), "the lock's calibration was edited after it was written; lock the references again");
    if let Some(prev) = a.against {
        ensure!(prev["manifestSha256"] == sha.as_str(), "the earlier comparison used other references; compare against the same lock");
        ensure!(prev["lockId"] == id.as_str(), "the earlier comparison used another calibration of these references (lock {}, now {}); compare against the same lock",
            prev["lockId"].as_str().map_or("none", |x| &x[..x.len().min(12)]), &id[..12]);
    }
    if let Some(o) = a.out { gb_core::file_access::create_dir_all(o)?; }
    let mut sources = vec![];
    let mut findings: Vec<Value> = lock["findings"].as_array().cloned().unwrap_or_default();
    let mut tiles = vec![];
    let lock_space = lock["units"]["space"].as_str().unwrap_or("recipe");
    let units_ok = subject.units["space"] == lock_space;
    if !units_ok {
        findings.push(json!({"code": "reference.units", "severity": "error", "source": "lock", "units": subject.units,
            "detail": format!("{} is in {} units and the lock in {lock_space} units: no view is scored. {}", subject.label,
                subject.units["space"].as_str().unwrap_or("unknown"), subject.units["reason"].as_str().unwrap_or(""))}));
    }
    if units_ok && a.out.is_some() {
        let count=m.sources.iter().filter(|s| lock["sources"][&s.id]["status"]=="calibrated").count();
        if count>0 { gb_render::picture_size::sheet(480,360,count,count.min(3),true)?; }
    }
    let mismatch = json!({"status": "unevaluated", "code": "reference.units", "reason": format!("the subject's units ({}) do not match the lock's ({lock_space})", subject.units["space"].as_str().unwrap_or("unknown"))});
    let stems: Vec<_> = m.sources.iter().flat_map(|s| [format!("overlay_{}", s.id), format!("rig_{}", s.id)]).collect();
    let leaves = crate::portable_name::names(&stems, ".png", 255);
    for (s, names) in m.sources.iter().zip(leaves.chunks_exact(2)) {
        let (overlay, rig) = (&names[0], &names[1]);
        let row = if units_ok { &lock["sources"][&s.id] } else { &mismatch };
        let (v, f, tile) = compare_source(&dir, s, row, subject, a, (overlay, rig))?;
        findings.extend(f);
        if let Some(t) = tile { tiles.push(t); }
        sources.push(v);
    }
    findings.extend(contradictions(&m, &sources));
    let design = match a.measured {
        Some((p, on)) => design_proportions(&m.design, Some(p.clone()), on),
        None => match a.owners.as_ref().and_then(|o| o.asset) {
            Some(asset) => design_proportions(&m.design, Some(crate::diag::proportions(asset)), "the recipe build compared"),
            None => design_proportions(&m.design, None, ""),
        },
    };
    for r in design["proportions"].as_array().into_iter().flatten().filter(|r| r["status"] == "fail") {
        findings.push(json!({"code": "reference.proportion", "severity": if r["required"] == true { "error" } else { "warning" }, "source": "design", "detail": format!("{} is {} (target {} ± {})", r["name"], r["actual"], r["target"], r["tolerance"])}));
    }
    let mut out = json!({"format": "globberator.referenceComparison", "version": 1, "manifest": manifest_path, "manifestSha256": sha, "lockId": id,
        "subject": subject.label, "units": subject.units, "lod": subject.lod, "frame": "rest", "brief": m.brief, "design": design,
        "assumptions": m.design.assumptions, "sources": sources});
    if let Some(prev) = a.against {
        let (d, f) = against(&out, prev);
        out["against"] = d;
        findings.extend(f);
    }
    for f in &mut findings {
        if f.get("reproduce").is_none() { f["reproduce"] = json!(a.reproduce); }
        if f.get("lod").is_none() { f["lod"] = json!(subject.lod); }
        if f.get("frame").is_none() { f["frame"] = json!({"pose": "rest", "time": null}); }
    }
    out["checks"] = checks_summary(&out);
    out["findings"] = json!(findings);
    out["pass"] = out["checks"]["pass"].clone();
    if let Some(o) = a.out {
        if !tiles.is_empty() {
            let sheet = gb_render::contact_sheet(&tiles, tiles.len().min(3), Some(&format!("reference comparison: {}", Path::new(&subject.label).file_name().map_or(subject.label.clone(), |n| n.to_string_lossy().into_owned()))))?;
            sheet.save(&o.join("sheet.png"))?;
            out["sheet"] = json!(o.join("sheet.png"));
        }
        gb_core::file_access::write(o.join("findings.json"), crate::jsfmt::pretty(&out["findings"]) + "\n")?;
        gb_core::file_access::write(o.join("comparison.json"), crate::jsfmt::pretty(&out) + "\n")?;
        out["report"] = json!(o.join("comparison.json"));
    }
    Ok(out)
}

/// A declared check as reported, scored or not: only an approved design
/// source can require one.
fn check_row(s: &SourceSpec, c: &DesignCheck) -> Value {
    let mut row = json!({"name": c.name, "metric": c.metric, "required": c.required && s.role == "design" && s.approved, "min": c.min, "max": c.max});
    if c.required && !(s.role == "design" && s.approved) { row["note"] = json!("advisory: only an approved design source can require a check"); }
    row
}

fn severity(s: &SourceSpec, hard: bool) -> &'static str {
    match (s.role.as_str(), s.approved, hard) { ("design", true, true) => "error", ("design", _, _) => "warning", _ => "advisory" }
}

#[allow(clippy::type_complexity)]
fn compare_source(dir: &Path, s: &SourceSpec, row: &Value, subject: &Subject, a: &CompareArgs, files: (&str, &str)) -> Result<(Value, Vec<Value>, Option<(String, Image)>)> {
    let mut base = json!({"id": s.id, "role": s.role, "approved": s.approved, "confidence": s.confidence, "provenance": s.provenance,
        "view": s.camera.view, "holdout": s.holdout, "pose": s.pose, "note": s.note});
    let checks_unevaluated = |why: &str| -> Value { json!(s.checks.iter().map(|c| check_row(s, c).as_object().cloned().map(|mut r| {
        r.insert("status".into(), json!("unevaluated")); r.insert("reason".into(), json!(why)); Value::Object(r) }).unwrap_or_default()).collect::<Vec<_>>()) };
    if row["status"] != "calibrated" {
        let why = row["reason"].as_str().unwrap_or("not in the lock").to_string();
        base["status"] = json!("unevaluated");
        base["reason"] = json!(why);
        base["checks"] = checks_unevaluated(&why);
        return Ok((base, vec![], None));
    }
    let t = transform_of(row, &s.camera.view)?;
    let img = load_reference(dir, s, s.image.as_ref().unwrap())?;
    let (w, h) = (img.w, img.h);
    let ras = rasterize(subject, &t, w, h);
    let span = row["spanPx"].as_f64().unwrap_or(1.0).max(1.0);
    let valid: Vec<bool> = img.ignored.iter().map(|x| !x).collect();
    let model: Vec<bool> = ras.region.iter().map(|&r| r >= 0).collect();
    let (mut inter, mut union, mut ref_valid, mut ref_all) = (0usize, 0usize, 0usize, 0usize);
    let (mut missing, mut excess) = (vec![], vec![]);
    for i in 0..w * h {
        if img.fg[i] { ref_all += 1; }
        if !valid[i] { continue; }
        if img.fg[i] { ref_valid += 1; }
        match (img.fg[i], model[i]) {
            (true, true) => { inter += 1; union += 1; }
            (true, false) => { union += 1; missing.push(i); }
            (false, true) => { union += 1; excess.push(i); }
            _ => {}
        }
    }
    let iou = if union > 0 { inter as f64 / union as f64 } else { f64::NAN };
    // Symmetric contour distance between the two outlines, skipping ignored pixels.
    // Outlines from usable pixels only: an ignored pixel is neither a query
    // nor a nearest target, and an ignored neighbour never makes an outline,
    // so the edge of an ignore area or the crop is not one and nothing drawn
    // inside them can change the result.
    let (br, bm) = (usable_boundary(w, h, &img.fg, &valid), usable_boundary(w, h, &model, &valid));
    let contour = if !br.iter().any(|x| *x) || !bm.iter().any(|x| *x) {
        json!({"status": "unavailable", "reason": "an outline is empty outside the ignored areas"})
    } else {
        let (dr, dm) = (edt(w, h, &br), edt(w, h, &bm));
        let mut d: Vec<f64> = (0..w * h).filter(|&i| br[i]).map(|i| dm[i].sqrt()).chain((0..w * h).filter(|&i| bm[i]).map(|i| dr[i].sqrt())).collect();
        d.sort_by(f64::total_cmp);
        let pct = |p: f64| d[((d.len() as f64 - 1.0) * p).round() as usize];
        let (md, p95) = (pct(0.5), pct(0.95));
        json!({"medianPx": r4(md), "p95Px": r4(p95), "spanPx": r4(span), "median": r6(md / span), "p95": r6(p95 / span)})
    };
    // Landmarks.
    let mut lms = vec![];
    let (mut usable, mut sum) = (0usize, 0.0);
    for (n, l) in &s.landmarks {
        let mut r = json!({"name": n, "anchor": l.anchor, "visible": l.visible});
        let ignored = l.at.is_some_and(|p| img.ignored.get((p[1].max(0.0) as usize).min(h - 1) * w + (p[0].max(0.0) as usize).min(w - 1)) == Some(&true));
        match (l.at, l.model.as_ref().and_then(|mr| subject.model_point(mr))) {
            _ if !l.visible => { r["status"] = json!("occluded"); }
            _ if ignored => { r["status"] = json!("ignored"); }
            (Some(at), Some(p)) => {
                let px = t.pixel(p);
                let e = sub2(px, at);
                usable += 1;
                sum += len2(e) / span;
                r["status"] = json!("measured");
                r["at"] = json!(at);
                r["model"] = json!([r4(px[0]), r4(px[1])]);
                r["errorPx"] = json!(r4(len2(e)));
                r["error"] = json!(r6(len2(e) / span));
                r["offset"] = json!(t.world_delta(e));
            }
            (None, _) => { r["status"] = json!("unavailable"); r["reason"] = json!("no image position"); }
            (Some(_), None) => { r["status"] = json!("unavailable"); r["reason"] = json!(format!("no model point on {}", subject.label)); }
        }
        lms.push(r);
    }
    let mut f: Vec<Value> = vec![];
    let evidence = a.out.map(|o| o.join(files.0));
    let mut push = |mut x: Value| {
        x["source"] = json!(s.id); x["view"] = json!(s.camera.view); x["role"] = json!(s.role); x["holdout"] = json!(s.holdout);
        if let Some(e) = &evidence { x["evidence"] = json!(e); }
        f.push(x);
    };
    for r in lms.iter().filter(|r| r["status"] == "measured") {
        let e = r["error"].as_f64().unwrap_or(0.0);
        if e > 0.02 {
            let owner = r["name"].as_str().and_then(|n| s.landmarks[n].model.as_ref()).and_then(|m| m.region.clone().or(m.bone.clone()));
            push(json!({"code": "reference.landmark", "severity": severity(s, false), "landmark": r["name"], "region": owner,
                "detail": format!("{} is {:.1} px ({:.1}% of the span) from the reference, model minus reference {}", r["name"].as_str().unwrap_or(""), r["errorPx"].as_f64().unwrap_or(0.0), 100.0 * e, r["offset"]),
                "measure": {"errorPx": r["errorPx"], "error": r["error"], "offset": r["offset"]}}));
        }
    }
    // Region labels: what the reference says each group of regions covers.
    let mut regions = vec![];
    let mut outlines: Vec<(Vec<usize>, Vec<usize>)> = vec![];
    let names: Vec<String> = subject.regions.clone();
    if let Some(labels) = &img.labels {
        let rm = s.regions.as_ref().unwrap();
        for (li, ln) in img.label_names.iter().enumerate() {
            let ids: Vec<i32> = rm.labels[ln].regions.iter().filter_map(|n| names.iter().position(|x| x == n).map(|p| p as i32)).collect();
            let want: Vec<usize> = (0..w * h).filter(|&i| valid[i] && labels[i] == li as i32).collect();
            let have: Vec<usize> = (0..w * h).filter(|&i| valid[i] && ids.contains(&ras.region[i])).collect();
            let row = region_row(&t, w, h, band_px(&t, subject.voxel), ln, &rm.labels[ln].regions, &want, &have);
            if row["significant"] == true {
                let mut x = json!({"code": "reference.region", "severity": severity(s, false), "region": ln, "regions": rm.labels[ln].regions,
                    "detail": format!("{ln}: {}", row["change"]["summary"].as_str().unwrap_or("")), "measure": row.clone()});
                x["owner"] = owners(a.owners.as_ref(), &rm.labels[ln].regions, subject);
                x["suggest"] = suggest(a.owners.as_ref(), &rm.labels[ln].regions, &row["change"]);
                push(x);
                outlines.push((want, have));
            }
            regions.push(row);
        }
    }
    // Every discrepant pixel, laid on the model region that owns or is
    // nearest to it.
    let near = nearest_region(&ras);
    let mut by_region: BTreeMap<i32, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for &i in &missing { by_region.entry(near[i]).or_default().0.push(i); }
    for &i in &excess { by_region.entry(ras.region[i]).or_default().1.push(i); }
    let min_px = (0.002 * ref_valid as f64).max(12.0);
    let mut attributed = vec![];
    for (r, (mi, ex)) in &by_region {
        if *r < 0 { continue; }
        let name = subject.region_name(*r as u32);
        let have: Vec<usize> = (0..w * h).filter(|&i| valid[i] && ras.region[i] == *r).collect();
        let extra: std::collections::HashSet<usize> = ex.iter().copied().collect();
        let mut want: Vec<usize> = have.iter().copied().filter(|i| !extra.contains(i)).collect();
        want.extend(mi.iter().copied());
        let change = describe_change(&t, w, &want, &have);
        let row = json!({"region": name, "missingPx": mi.len(), "excessPx": ex.len(), "change": change});
        if (mi.len() + ex.len()) as f64 >= min_px && img.labels.is_none() {
            let mut x = json!({"code": "reference.shape", "severity": severity(s, false), "region": name,
                "detail": format!("{name}: {} px missing, {} px extra; {}", mi.len(), ex.len(), change["summary"].as_str().unwrap_or("")), "measure": row.clone()});
            x["owner"] = owners(a.owners.as_ref(), std::slice::from_ref(&name), subject);
            x["suggest"] = suggest(a.owners.as_ref(), std::slice::from_ref(&name), &change);
            push(x);
        }
        attributed.push(row);
    }
    // Gaps: reference holes the model fills, and model holes the reference fills.
    let mut gaps = vec![];
    for (kind, src, other) in [("gapClosed", &img.fg, &model), ("gapOpened", &model, &img.fg)] {
        for hole in holes(w, h, src) {
            if hole.len() < 12 || hole.iter().any(|&i| !valid[i]) { continue; }
            let covered = hole.iter().filter(|&&i| other[i]).count() as f64 / hole.len() as f64;
            if covered < 0.5 { continue; }
            let (c, _, bb) = stats(w, &hole).unwrap();
            let region = { let k = near[(c[1] as usize).min(h - 1) * w + (c[0] as usize).min(w - 1)]; (k >= 0).then(|| subject.region_name(k as u32)) };
            let row = json!({"kind": kind, "areaPx": hole.len(), "covered": r4(covered), "bounds": bb, "centre": [r4(c[0]), r4(c[1])], "region": region});
            let mut x = json!({"code": format!("reference.{kind}"), "severity": severity(s, false), "region": region,
                "detail": if kind == "gapClosed" { format!("a {} px gap in the reference is {:.0}% filled on the model, near {}", hole.len(), 100.0 * covered, region.as_deref().unwrap_or("?")) }
                    else { format!("the model has a {} px gap the reference fills, near {}", hole.len(), region.as_deref().unwrap_or("?")) },
                "measure": row.clone()});
            if let Some(rn) = &region {
                x["owner"] = owners(a.owners.as_ref(), std::slice::from_ref(rn), subject);
                // A gap opens or closes by resizing or moving the part next to it.
                x["suggest"] = suggest(a.owners.as_ref(), std::slice::from_ref(rn), &json!({"summary": format!("{kind}: shorter or shifted")}));
            }
            push(x);
            gaps.push(row);
        }
    }
    // The legacy 32-strip outer profile, for comparison with older checks.
    let profile_ref = crate::silhouette::mask_profile(w, h, &img.fg, false);
    let pts: Vec<[f64; 2]> = subject.positions.iter().map(|p| t.pixel(*p)).collect();
    let profile_model = crate::silhouette::points_profile(&pts, &subject.indices);
    let legacy = match (profile_ref, profile_model) {
        (Some(pr), Ok(pm)) => json!({"difference": r6(pr.iter().zip(&pm).map(|(&x, &y)| if (x < 0.0) != (y < 0.0) { 1.0 } else { (x - y).abs() }).sum::<f64>() / 64.0), "model": pm}),
        _ => json!({"status": "unavailable"}),
    };
    let metrics = json!({"iou": if iou.is_nan() { Value::Null } else { json!(r6(iou)) }, "contour": contour,
        "coverage": if ref_all > 0 { json!(r6(ref_valid as f64 / ref_all as f64)) } else { Value::Null },
        "referencePx": ref_valid, "modelPx": model.iter().zip(&valid).filter(|(m, v)| **m && **v).count(), "missingPx": missing.len(), "excessPx": excess.len(),
        "ignoredPx": img.ignored.iter().filter(|x| **x).count(),
        "landmarks": {"usable": usable, "total": s.landmarks.len(), "meanError": if usable > 0 { json!(r6(sum / usable as f64)) } else { Value::Null }, "rows": lms}});
    // Declared checks.
    let mut checks = vec![];
    for c in &s.checks {
        let value = match c.metric.as_str() {
            "iou" => metrics["iou"].as_f64(),
            "contourP95" => metrics["contour"]["p95"].as_f64(),
            "landmark" => lms.iter().find(|r| r["name"] == c.landmark.as_deref().unwrap_or("")).and_then(|r| r["error"].as_f64()),
            _ => regions.iter().find(|r| r["label"] == c.region.as_deref().unwrap_or("")).and_then(|r| r["iou"].as_f64()),
        };
        let mut row = check_row(s, c);
        match value {
            None => { row["status"] = json!("unevaluated"); row["reason"] = json!("the measure is unavailable"); }
            Some(v) => {
                let ok = c.min.is_none_or(|m| v >= m) && c.max.is_none_or(|m| v <= m);
                row["value"] = json!(v);
                row["status"] = json!(if ok { "pass" } else { "fail" });
                if !ok {
                    push(json!({"code": "reference.check", "severity": severity(s, row["required"] == true), "check": c.name,
                        "detail": format!("{}: {} is {v:.4}, {}", c.name, c.metric, c.min.map(|m| format!("at least {m} required")).or(c.max.map(|m| format!("at most {m} allowed"))).unwrap_or_default())}));
                }
            }
        }
        checks.push(row);
    }
    let tile = a.out.map(|o| -> Result<(String, Image)> {
        let img_o = overlay(&img, &ras, &lms, &outlines);
        img_o.save(&o.join(files.0))?;
        if subject.dominant.is_some() { rig_overlay(&img, &ras, &t, subject).save(&o.join(files.1))?; }
        let name = if s.id == s.camera.view { s.id.clone() } else { format!("{} ({})", s.id, s.camera.view) };
        Ok((format!("{name}{}", if s.holdout { " held out" } else { "" }), fit(&img_o, 480, 360)))
    }).transpose()?;
    base["status"] = json!("evaluated");
    base["extent"] = reference_extent(&img, &t);
    base["transform"] = row["transform"].clone();
    base["calibration"] = json!({"kind": row["calibration"], "residualPx": row["residualPx"], "spanPx": row["spanPx"], "verified": row["verified"], "locked": true});
    base["mask"] = json!({"mode": img.mode, "threshold": img.threshold, "size": [w, h]});
    base["metrics"] = metrics;
    base["regions"] = json!(regions);
    base["attributed"] = json!(attributed);
    base["gaps"] = json!(gaps);
    base["legacyProfile"] = legacy;
    base["checks"] = json!(checks);
    if let Some(o) = a.out {
        base["overlay"] = json!(o.join(files.0));
        if subject.dominant.is_some() { base["rigOverlay"] = json!(o.join(files.1)); }
    }
    Ok((base, f, tile))
}

/// Pixels within `band` of the other mask are not counted as a difference:
/// a remesh moves a boundary by up to half a voxel, and at least a pixel.
fn band_px(t: &Transform, voxel: Option<f64>) -> f64 { voxel.map_or(1.5, |v| (0.5 * v * t.scale).max(1.5)) }

#[allow(clippy::too_many_arguments)]
fn region_row(t: &Transform, w: usize, h: usize, band_px: f64, label: &str, regions: &[String], want: &[usize], have: &[usize]) -> Value {
    let inter = have.iter().filter(|i| want.binary_search(i).is_ok()).count();
    let union = want.len() + have.len() - inter;
    let change = describe_change(t, w, want, have);
    let missing = want.len() - inter;
    let excess = have.len() - inter;
    let (mut mw, mut mh) = (vec![false; w * h], vec![false; w * h]);
    for &i in want { mw[i] = true; }
    for &i in have { mh[i] = true; }
    let (dw, dh) = (edt(w, h, &mw), edt(w, h, &mh));
    let band = band_px * band_px;
    let missing_beyond = want.iter().filter(|&&i| dh[i] > band).count();
    let excess_beyond = have.iter().filter(|&&i| dw[i] > band).count();
    let significant = (missing_beyond + excess_beyond) as f64 >= (0.05 * want.len().max(have.len()) as f64).max(6.0);
    json!({"label": label, "regions": regions, "status": if union == 0 { "unavailable" } else { "evaluated" },
        "iou": if union > 0 { json!(r6(inter as f64 / union as f64)) } else { Value::Null },
        "referencePx": want.len(), "modelPx": have.len(), "missingPx": missing, "excessPx": excess,
        "beyondBand": {"bandPx": r4(band_px), "missingPx": missing_beyond, "excessPx": excess_beyond}, "change": change, "significant": significant && union > 0})
}

/// The instance, bones and sculpt ops behind a set of engine regions.
fn owners(o: Option<&Owners>, regions: &[String], subject: &Subject) -> Value {
    let base = |n: &str| n.strip_suffix("_L").or(n.strip_suffix("_R")).unwrap_or(n).to_string();
    let bases: Vec<String> = regions.iter().map(|n| base(n)).collect();
    let mut instances = vec![];
    let mut ops = vec![];
    if let Some(o) = o {
        let r = &o.recipe.0;
        for list in ["parts", "limbs"] {
            for (i, p) in r[list].as_array().into_iter().flatten().enumerate() {
                if p["uid"].as_str().is_some_and(|u| bases.iter().any(|b| b == u)) { instances.push(format!("/{list}/{i}")); }
            }
        }
        if bases.iter().any(|b| b == "body") { instances.push("/spine".into()); }
        for (i, op) in r["sculpt"]["ops"].as_array().into_iter().flatten().enumerate() {
            let t = op["target"].as_str().map(base);
            let g = op["group"].as_array().map(|g| g.iter().filter_map(|x| x.as_str()).map(base).collect::<Vec<_>>()).unwrap_or_default();
            if t.as_ref().is_some_and(|t| bases.contains(t)) || g.iter().any(|x| bases.contains(x)) { ops.push(json!({"id": op["id"], "path": format!("/sculpt/ops/{i}")})); }
        }
    }
    let bones: Vec<&String> = subject.bones.iter().map(|b| &b.0).filter(|n| bases.iter().any(|b| n.starts_with(b.as_str()))).take(8).collect();
    json!({"regions": regions, "instances": instances, "bones": bones, "sculptOps": ops})
}

/// A few numeric controls on the owning instances to try, with bounds from
/// the brief's limits or a quarter either way.
fn suggest(o: Option<&Owners>, regions: &[String], change: &Value) -> Value {
    let Some(o) = o else { return json!([]) };
    let summary = change["summary"].as_str().unwrap_or("");
    let resize = ["longer", "shorter", "broader", "narrower"].iter().any(|w| summary.contains(w));
    let shift = summary.contains("shifted");
    let owner = owners(Some(o), regions, &Subject { label: String::new(), lod: String::new(), positions: vec![], indices: vec![], region: vec![], regions: vec![], bones: vec![], dominant: None, voxel: None, units: Value::Null });
    let mut out = vec![];
    for inst in owner["instances"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
        let Some(v) = o.recipe.0.pointer(inst) else { continue };
        let mut leaves = vec![];
        numeric_leaves(v, inst.to_string(), &mut leaves);
        for (path, x) in leaves {
            let key = path.rsplit('/').find(|k| k.parse::<usize>().is_err()).unwrap_or("");
            let wanted = (resize && matches!(key, "w" | "h" | "radii" | "front" | "back" | "out" | "in" | "r" | "radius" | "segments" | "length" | "scale" | "b" | "a" | "lengths"))
                || (shift && matches!(key, "theta" | "depth" | "u" | "bind" | "at" | "center" | "x" | "y" | "z"));
            if !wanted || path.ends_with("/version") { continue; }
            let bounds = o.limits.get(&path).copied().unwrap_or(if x == 0.0 { [-0.05, 0.05] } else { let d = 0.25 * x.abs(); [x - d, x + d] });
            out.push(json!({"path": path, "value": x, "min": r6(bounds[0]), "max": r6(bounds[1]), "why": summary}));
            if out.len() >= 6 { break; }
        }
    }
    json!(out)
}

fn numeric_leaves(v: &Value, at: String, out: &mut Vec<(String, f64)>) {
    match v {
        Value::Number(n) => if let Some(x) = n.as_f64() { out.push((at, x)) },
        Value::Array(a) => for (i, x) in a.iter().enumerate() { numeric_leaves(x, format!("{at}/{i}"), out) },
        Value::Object(o) => for (k, x) in o { if k != "uid" && k != "id" { numeric_leaves(x, format!("{at}/{k}"), out) } },
        _ => {}
    }
}

/// Views that see the same world axis must agree on the subject's extent
/// along it and on shared landmarks.
fn contradictions(m: &Manifest, rows: &[Value]) -> Vec<Value> {
    let mut f = vec![];
    let ev: Vec<(&SourceSpec, &Value)> = m.sources.iter().zip(rows).filter(|(_, r)| r["status"] == "evaluated").collect();
    for (i, (sa, ra)) in ev.iter().enumerate() {
        for (sb, rb) in &ev[i + 1..] {
            for axis in 0..3 {
                let (Some(ea), Some(eb)) = (extent(sa, ra, axis), extent(sb, rb, axis)) else { continue };
                let tol = (0.03 * ea.1.max(eb.1)).max(3.0 / scale_of(ra).min(scale_of(rb)));
                if (ea.1 - eb.1).abs() > tol {
                    f.push(json!({"code": "reference.contradiction", "severity": "warning", "source": sa.id, "other": sb.id,
                        "detail": format!("{} and {} disagree on the {} extent: {:.4} against {:.4}", sa.id, sb.id, AXIS[axis], ea.1, eb.1)}));
                }
            }
        }
    }
    f
}
fn scale_of(r: &Value) -> f64 { r["transform"]["scale"].as_f64().unwrap_or(1.0) }

/// A source's reference mask extent along a world axis (min, length), when
/// the view sees that axis and nothing ignored or the image edge cuts it.
fn extent(_s: &SourceSpec, row: &Value, axis: usize) -> Option<(f64, f64)> {
    let e = &row["extent"][AXIS[axis]];
    (e["cut"] == false).then(|| (e["min"].as_f64().unwrap_or(0.0), e["length"].as_f64().unwrap_or(0.0)))
}

/// The reference silhouette's world range on the view's two axes. An end
/// that touches the image edge or an ignored pixel is marked cut.
fn reference_extent(img: &RefImage, t: &Transform) -> Value {
    let (w, h) = (img.w, img.h);
    let fg: Vec<usize> = (0..w * h).filter(|&i| img.fg[i]).collect();
    let Some((_, _, bb)) = stats(w, &fg) else { return json!({}) };
    let near_cut = |i: usize| { let (x, y) = (i % w, i / w); x == 0 || y == 0 || x + 1 == w || y + 1 == h
        || [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| { let (nx, ny) = (x as i64 + dx, y as i64 + dy);
            nx >= 0 && ny >= 0 && nx < w as i64 && ny < h as i64 && img.ignored[ny as usize * w + nx as usize] }) || img.ignored[i] };
    let mut out = serde_json::Map::new();
    for k in 0..2 {
        let (lo, hi) = ([bb[0], bb[1]][k] as f64, [bb[2], bb[3]][k] as f64 + 1.0);
        let cut = fg.iter().any(|&i| { let c = if k == 0 { i % w } else { i / w }; (c == [bb[0], bb[1]][k] || c == [bb[2], bb[3]][k]) && near_cut(i) });
        let sign = if k == 0 { t.flip * t.view[0].1 } else { t.view[1].1 };
        let a = (lo - t.origin[k]) / t.scale * sign;
        let b = (hi - t.origin[k]) / t.scale * sign;
        out.insert(AXIS[t.view[k].0].into(), json!({"min": r6(a.min(b)), "length": r6((b - a).abs()), "cut": cut}));
    }
    Value::Object(out)
}

fn design_proportions(d: &Design, p: Option<Value>, measured_on: &str) -> Value {
    let known = p.is_some();
    let rows: Vec<Value> = d.proportions.iter().map(|(n, t)| {
        let actual = p.as_ref().and_then(|p| p["ratios"][n]["ratio"].as_f64());
        match actual {
            None => {
                let why = p.as_ref().map(|p| &p["unavailableRatios"][n]).filter(|v| !v.is_null());
                let reason = if !known { "proportions are measured on a recipe build" }
                    else if let Some(reason) = why.and_then(|v| v["reason"].as_str()) { reason }
                    else { p.as_ref().and_then(|p| p["legacyBaseline"]["unavailable"].as_str()).unwrap_or("unknown proportion") };
                let mut row = json!({"name": n, "target": t.target, "tolerance": t.tolerance, "required": t.required, "status": "unevaluated", "reason":reason});
                if let Some(instances) = why.and_then(|v| v.get("instances")) { row["instances"] = instances.clone(); }
                row
            },
            Some(a) => json!({"name": n, "target": t.target, "tolerance": t.tolerance, "required": t.required, "actual": r6(a),
                "status": if (a - t.target).abs() <= t.tolerance { "pass" } else { "fail" }}),
        }
    }).collect();
    json!({"proportions": rows, "assumptions": d.assumptions, "measuredOn": if known { measured_on } else { "nothing: no recipe build" }})
}

/// Every declared check by status, and whether the required ones pass. An
/// unevaluated required check does not pass.
fn checks_summary(c: &Value) -> Value {
    let mut by: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for s in c["sources"].as_array().into_iter().flatten() {
        for k in s["checks"].as_array().into_iter().flatten() {
            by.entry(k["status"].as_str().unwrap_or("unevaluated")).or_default()
                .push(json!({"source": s["id"], "name": k["name"], "required": k["required"], "value": k["value"], "reason": k["reason"]}));
        }
    }
    for k in c["design"]["proportions"].as_array().into_iter().flatten() {
        by.entry(k["status"].as_str().unwrap_or("unevaluated")).or_default().push(json!({"source": "design", "name": k["name"], "required": k["required"], "value": k["actual"]}));
    }
    let blocked = |st: &str| by.get(st).is_some_and(|v| v.iter().any(|x| x["required"] == true));
    let unevaluated_sources: Vec<Value> = c["sources"].as_array().into_iter().flatten().filter(|s| s["status"] != "evaluated")
        .map(|s| json!({"source": s["id"], "reason": s["reason"]})).collect();
    json!({"pass": !blocked("fail") && !blocked("unevaluated"), "passed": by.remove("pass").unwrap_or_default(), "failed": by.remove("fail").unwrap_or_default(),
        "unevaluated": by.remove("unevaluated").unwrap_or_default(), "unevaluatedSources": unevaluated_sources})
}

/// Gains, regressions and unchanged measures against an earlier comparison
/// with the same lock. A view that got worse is something to look at, not a failure.
pub fn against(now: &Value, prev: &Value) -> (Value, Vec<Value>) {
    let mut rows = vec![];
    let mut f = vec![];
    let mut fitted_better = false;
    for s in now["sources"].as_array().into_iter().flatten() {
        let Some(p) = prev["sources"].as_array().into_iter().flatten().find(|p| p["id"] == s["id"]) else { continue };
        if s["status"] != "evaluated" || p["status"] != "evaluated" {
            rows.push(json!({"source": s["id"], "status": "unevaluated"}));
            continue;
        }
        // Higher is better for iou; lower for the distances.
        let measures = [("iou", &s["metrics"]["iou"], &p["metrics"]["iou"], 1.0, 0.002), ("contourP95", &s["metrics"]["contour"]["p95"], &p["metrics"]["contour"]["p95"], -1.0, 0.005),
            ("landmarkError", &s["metrics"]["landmarks"]["meanError"], &p["metrics"]["landmarks"]["meanError"], -1.0, 0.005)];
        let (mut gains, mut losses, mut same) = (vec![], vec![], vec![]);
        for (n, a, b, sign, tol) in measures {
            let (Some(a), Some(b)) = (a.as_f64(), b.as_f64()) else { continue };
            let d = sign * (a - b);
            let row = json!({"measure": n, "before": b, "after": a});
            if d > tol { gains.push(row) } else if d < -tol { losses.push(row) } else { same.push(row) }
        }
        let mut regions = (vec![], vec![], vec![]);
        for r in s["regions"].as_array().into_iter().flatten() {
            // Disagreement beyond the remesh band, as a share of the region.
            let Some(q) = p["regions"].as_array().into_iter().flatten().find(|q| q["label"] == r["label"]) else { continue };
            let off = |x: &Value| -> Option<f64> { Some((x["beyondBand"]["missingPx"].as_u64()? + x["beyondBand"]["excessPx"].as_u64()?) as f64) };
            let (Some(a), Some(b)) = (off(r), off(q)) else { continue };
            let size = r["referencePx"].as_f64().unwrap_or(1.0).max(1.0);
            let row = json!({"label": r["label"], "before": {"iou": q["iou"], "offPx": b}, "after": {"iou": r["iou"], "offPx": a}});
            let tol = (0.02 * size).max(6.0);
            if b - a > tol { regions.0.push(row) } else if a - b > tol { regions.1.push(row) } else { regions.2.push(row) }
        }
        let verdict = if !losses.is_empty() || !regions.1.is_empty() { "regressed" } else if !gains.is_empty() || !regions.0.is_empty() { "improved" } else { "unchanged" };
        if verdict == "improved" && s["holdout"] != true { fitted_better = true; }
        rows.push(json!({"source": s["id"], "holdout": s["holdout"], "verdict": verdict, "gains": gains, "regressions": losses, "unchanged": same,
            "regions": {"gains": regions.0, "regressions": regions.1, "unchanged": regions.2}}));
    }
    for r in &rows {
        if r["verdict"] != "regressed" { continue; }
        let held = r["holdout"] == true;
        f.push(json!({"code": if held { "reference.heldOutRegression" } else { "reference.regression" }, "severity": "warning",
            "source": r["source"], "detail": format!("{} view {} regressed against {}{}: {}", r["source"].as_str().unwrap_or(""), if held { "(held out)" } else { "" }, prev["subject"].as_str().unwrap_or("the earlier candidate"),
                if held && fitted_better { ", while the fitted views improved: the change fits one angle only" } else { "" },
                r["regressions"].as_array().map(|v| v.iter().map(|x| format!("{} {} -> {}", x["measure"].as_str().unwrap_or(""), x["before"], x["after"])).collect::<Vec<_>>().join(", ")).unwrap_or_default()),
            "measure": r}));
    }
    (json!({"subject": prev["subject"], "sources": rows}), f)
}

// ---------------------------------------------------------------- images

/// Missing (red) and excess (blue) silhouette, ignored areas hatched, and for
/// each changed region its reference outline (green) and model outline
/// (magenta), with landmark errors drawn from reference to model.
fn overlay(img: &RefImage, ras: &Raster, lms: &[Value], outlines: &[(Vec<usize>, Vec<usize>)]) -> Image {
    let (w, h) = (img.w, img.h);
    let mut o = Image::new(w, h, [255, 255, 255]);
    for i in 0..w * h {
        let m = ras.region[i] >= 0;
        let c = match (img.fg[i], m) { (true, true) => [190, 190, 190], (true, false) => [220, 50, 47], (false, true) => [38, 110, 230], _ => [255, 255, 255] };
        let c = if img.ignored[i] { if (i % w + i / w) % 6 < 3 { [240, 210, 120] } else { c } } else { c };
        o.px[i] = c;
    }
    for (want, have) in outlines {
        for (px, colour) in [(want, [0, 150, 60]), (have, [200, 0, 160])] {
            let mut m = vec![false; w * h];
            for &i in px { m[i] = true; }
            for (i, _) in boundary(w, h, &m).iter().enumerate().filter(|(_, b)| **b) {
                let (x, y) = (i % w, i / w);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1)] { if x + dx < w && y + dy < h { o.px[(y + dy) * w + x + dx] = colour; } }
            }
        }
    }
    for r in lms.iter().filter(|r| r["status"] == "measured") {
        let at = [r["at"][0].as_f64().unwrap_or(0.0), r["at"][1].as_f64().unwrap_or(0.0)];
        let mp = [r["model"][0].as_f64().unwrap_or(0.0), r["model"][1].as_f64().unwrap_or(0.0)];
        line(&mut o, at, mp, [20, 20, 20]);
        mark(&mut o, at, [0, 150, 60]);
        mark(&mut o, mp, [200, 0, 160]);
    }
    o
}

/// The aligned raster coloured by each surface's strongest bone, with the
/// skeleton drawn over it.
fn rig_overlay(img: &RefImage, ras: &Raster, t: &Transform, s: &Subject) -> Image {
    let (w, h) = (img.w, img.h);
    let mut o = Image::new(w, h, [255, 255, 255]);
    let dom = s.dominant.as_ref().unwrap();
    for i in 0..w * h {
        if img.fg[i] && !img.ignored[i] { o.px[i] = [235, 235, 235]; }
        if ras.tri[i] < 0 { continue; }
        let v = s.indices[3 * ras.tri[i] as usize] as usize;
        let b = dom[v] as u32;
        let hsh = b.wrapping_mul(2654435761);
        o.px[i] = [100 + (hsh >> 8) as u8 % 140, 100 + (hsh >> 16) as u8 % 140, 100 + (hsh >> 24) as u8 % 140];
    }
    for (_, p, parent) in &s.bones {
        let a = t.pixel(*p);
        if let Some(pi) = parent { line(&mut o, t.pixel(s.bones[*pi].1), a, [30, 30, 30]); }
        mark(&mut o, a, [0, 0, 0]);
    }
    o
}

fn mark(o: &mut Image, p: [f64; 2], c: [u8; 3]) {
    for d in -3i64..=3 {
        for (x, y) in [(p[0] as i64 + d, p[1] as i64), (p[0] as i64, p[1] as i64 + d)] {
            if x >= 0 && y >= 0 { o.set(x as usize, y as usize, c); }
        }
    }
}

fn line(o: &mut Image, a: [f64; 2], b: [f64; 2], c: [u8; 3]) {
    let n = (len2(sub2(b, a)).ceil() as usize).clamp(1, 20000);
    for k in 0..=n {
        let f = k as f64 / n as f64;
        let (x, y) = (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f);
        if x >= 0.0 && y >= 0.0 { o.set(x as usize, y as usize, c); }
    }
}

/// Fit an image inside w x h (nearest), letterboxed.
fn fit(src: &Image, w: usize, h: usize) -> Image {
    let s = (w as f64 / src.w as f64).min(h as f64 / src.h as f64);
    let (nw, nh) = (((src.w as f64 * s) as usize).max(1), ((src.h as f64 * s) as usize).max(1));
    let mut o = Image::new(w, h, [245, 244, 240]);
    let (ox, oy) = ((w - nw) / 2, (h - nh) / 2);
    for y in 0..nh {
        for x in 0..nw {
            o.set(ox + x, oy + y, src.get(((x as f64 / s) as usize).min(src.w - 1), ((y as f64 / s) as usize).min(src.h - 1)));
        }
    }
    o
}

// ---------------------------------------------------------------- known projections

/// An orthographic silhouette of the subject (opaque on transparent), a
/// region label image and the manifest source that describes them: a known
/// projection to start from, or a stand-in until a drawing exists.
pub fn render_reference(subject: &Subject, view: &str, px_per_unit: f64, pad: f64, out: &Path, id: &str) -> Result<Value> {
    ensure!(px_per_unit.is_finite() && px_per_unit > 0.0 && pad.is_finite() && pad >= 0.0, "reference scale {px_per_unit} and padding {pad} must be finite; scale positive and padding nonnegative");
    gb_core::file_access::create_dir_all(out)?;
    let t0 = Transform::new(view, false, px_per_unit, [0.0; 2])?;
    let pts: Vec<[f64; 2]> = subject.positions.iter().map(|p| t0.pixel(*p)).collect();
    let lo = [0, 1].map(|k| pts.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
    let hi = [0, 1].map(|k| pts.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
    let origin = [(pad - lo[0]).round(), (pad - lo[1]).round()];
    let (w, h) = (((hi[0] - lo[0]) + 2.0 * pad).ceil() as usize, ((hi[1] - lo[1]) + 2.0 * pad).ceil() as usize);
    ensure!(w>0 && h>0 && w.checked_mul(h).is_some_and(|n| n <= 32 * 1024 * 1024), "reference image requested {w}x{h}; limit 33554432 pixels, nonzero dimensions; lower the scale or padding");
    let t = Transform::new(view, false, px_per_unit, origin)?;
    let ras = rasterize(subject, &t, w, h);
    let mut rgba = vec![0u8; w * h * 4];
    let mut labels = Image::new(w, h, [255, 255, 255]);
    let mut used = std::collections::BTreeSet::new();
    for i in 0..w * h {
        if ras.region[i] < 0 { continue; }
        rgba[4 * i..4 * i + 4].copy_from_slice(&[0, 0, 0, 255]);
        labels.px[i] = label_color(ras.region[i] as u32);
        used.insert(ras.region[i] as u32);
    }
    let leaves = crate::portable_name::names(&[id.to_owned(), format!("{id}_regions")], ".png", 255);
    let (image_name, regions_name) = (&leaves[0], &leaves[1]);
    let image = out.join(image_name);
    write_rgba(&image, w, h, &rgba)?;
    let regions = out.join(regions_name);
    labels.save(&regions)?;
    let labels_json: serde_json::Map<String, Value> = used.iter().map(|&r| (subject.region_name(r), json!({"color": label_color(r), "regions": [subject.region_name(r)]}))).collect();
    Ok(json!({"id": id, "role": "design", "approved": false, "provenance": format!("orthographic render of {}", subject.label), "confidence": "measured",
        "image": image_name, "camera": {"view": view, "projection": "orthographic"}, "pose": "rest",
        "calibration": {"scale": px_per_unit, "origin": origin}, "mask": {"mode": "alpha", "threshold": 128},
        "regions": {"image": regions_name, "labels": labels_json}}))
}

fn label_color(r: u32) -> [u8; 3] {
    let h = (r + 1).wrapping_mul(2654435761);
    [40 + (h >> 8) as u8 % 180, 40 + (h >> 16) as u8 % 180, 40 + (h >> 24) as u8 % 180]
}

fn write_rgba(path: &Path, w: usize, h: usize, rgba: &[u8]) -> Result<()> {
    use std::io::Write;
    let pending = gb_core::file_access::Output::replace(path)?;
    let mut file = std::io::BufWriter::new(gb_core::asset_io::writer(pending.create()?,path,gb_core::asset_io::DATA_BYTES));
    let mut e = png::Encoder::new(&mut file, w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let mut writer = e.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    file.flush()?;
    drop(file);
    Ok(pending.finish()?)
}

/// Search the suggested controls (or `spec`'s variables) for a better fit to
/// the fitted views, inside the brief's limits, then compare the result with
/// the start on every view, held-out ones included.
pub fn propose(recipe: &gb_core::Recipe, lock: &Value, lock_path: &Path, subject: &Subject, out: &Path, rounds: Option<u32>, spec: Option<Value>) -> Result<Value> {
    ensure!(!gb_core::file_access::exists(out.join("proposal.json")), "choose a fresh output directory");
    gb_core::file_access::create_dir_all(out)?;
    let (m, _, _) = load_manifest(Path::new(lock["manifest"].as_str().context("lock manifest")?))?;
    let asset = gb_rig::assemble(recipe, &Default::default())?;
    let base_args = |dir: PathBuf, prev: Option<&Value>, r: &gb_core::Recipe, a: &gb_rig::Asset| -> Result<Value> {
        compare(lock, &Subject::from_asset(a, &dir.display().to_string()), &CompareArgs { out: Some(&dir), against: prev,
            owners: Some(Owners { recipe: r, asset: Some(a), limits: m.design.limits.clone() }), measured: None, reproduce: format!("globberator reference propose RECIPE --lock {}", lock_path.display()) })
    };
    let _ = subject;
    let before = base_args(out.join("before"), None, recipe, &asset)?;
    let fitted: Vec<&SourceSpec> = m.sources.iter().filter(|s| !s.holdout && lock["sources"][&s.id]["status"] == "calibrated").collect();
    ensure!(!fitted.is_empty(), "no calibrated view that is not held out: nothing to fit");
    gb_core::file_access::write(out.join("lock.json"), crate::jsfmt::pretty(lock) + "\n")?;
    let fitted_ids: Vec<&str> = fitted.iter().map(|s| s.id.as_str()).collect();
    let objectives = || -> Vec<Value> { fitted.iter().map(|s| json!({"metric": "reference", "name": format!("lock.json#{}", s.id)})).collect() };
    let spec = match spec {
        Some(mut s) => {
            // Reference objectives score this lock's fitted views only; a spec
            // without one gets them all.
            let mut any = false;
            for o in s["objectives"].as_array().into_iter().flatten().filter(|o| o["metric"] == "reference") {
                let name = o["name"].as_str().unwrap_or("");
                let (file, source) = name.split_once('#').unwrap_or((name, ""));
                ensure!(file == "lock.json", "reference objective {name}: name the run's lock as lock.json#SOURCE (propose copies the current lock there)");
                ensure!(fitted_ids.contains(&source), "reference objective {name}: {source} is not a calibrated view that is not held out; fit one of {fitted_ids:?}");
                any = true;
            }
            if !any {
                let mut o = s["objectives"].as_array().cloned().unwrap_or_default();
                o.extend(objectives());
                s["objectives"] = json!(o);
            }
            s
        }
        None => {
            // Suggestions from the fitted views only: a held-out view is
            // never the source of a change.
            let mut vars: Vec<Value> = vec![];
            for f in before["findings"].as_array().into_iter().flatten().filter(|f| f["source"].as_str().is_some_and(|x| fitted_ids.contains(&x))) {
                for sg in f["suggest"].as_array().into_iter().flatten() {
                    if vars.len() < 6 && !vars.iter().any(|v| v["path"] == sg["path"]) {
                        vars.push(json!({"path": sg["path"], "min": sg["min"], "max": sg["max"]}));
                    }
                }
            }
            ensure!(!vars.is_empty(), "the comparison suggests no controls; pass --spec with variables");
            json!({"variables": vars, "rounds": rounds.unwrap_or(2), "objectives": objectives()})
        }
    };
    for v in spec["variables"].as_array().into_iter().flatten() {
        let path = v["path"].as_str().unwrap_or("");
        if let Some(l) = m.design.limits.get(path) {
            ensure!(v["min"].as_f64().is_some_and(|x| x >= l[0]) && v["max"].as_f64().is_some_and(|x| x <= l[1]), "{path} must stay inside the brief's limits {l:?}");
        }
    }
    gb_core::file_access::write(out.join("search.json"), crate::jsfmt::pretty(&spec) + "\n")?;
    let (best, search) = crate::optimize::search_value(recipe, &spec, out)?;
    gb_core::file_access::write(out.join("proposal.json"), crate::jsfmt::pretty(&best.0) + "\n")?;
    let best_asset = gb_rig::assemble(&best, &Default::default())?;
    let after = base_args(out.join("after"), Some(&before), &best, &best_asset)?;
    Ok(json!({"proposal": out.join("proposal.json"), "changes": search["changes"], "evaluations": search["evaluations"], "fittedViews": fitted.iter().map(|s| &s.id).collect::<Vec<_>>(),
        "objectiveViews": spec["objectives"].as_array().into_iter().flatten().filter(|o| o["metric"] == "reference").filter_map(|o| o["name"].as_str()?.split_once('#').map(|x| x.1.to_string())).collect::<Vec<_>>(),
        "heldOut": m.sources.iter().filter(|s| s.holdout).map(|s| &s.id).collect::<Vec<_>>(),
        "against": after["against"], "findings": after["findings"].as_array().into_iter().flatten().filter(|f| f["code"].as_str().is_some_and(|c| c.contains("egression"))).collect::<Vec<_>>(),
        "before": before["report"], "after": after["report"], "search": out.join("search.json")}))
}

/// The reference gate for `check`: required declared checks must pass and
/// be evaluated.
pub fn gate(c: &Value) -> Value {
    json!({"gate": "reference", "pass": c["checks"]["pass"], "class": "design", "blocking": true,
        "failed": c["checks"]["failed"], "unevaluated": c["checks"]["unevaluated"], "detail": {"report": c["report"], "sheet": c["sheet"]}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_reference_preserves_transparency_and_straight_region_colors() {
        let dir = std::env::temp_dir().join(format!("gb-png-region-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 3, 1);
            encoder.set_color(png::ColorType::Indexed);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_palette(vec![183, 54, 19, 25, 76, 123, 1, 2, 3]);
            encoder.set_trns(vec![0, 128, 255]);
            encoder.write_header().unwrap().write_image_data(&[0, 1, 2]).unwrap();
        }
        std::fs::write(dir.join("indexed.png"), bytes).unwrap();
        let spec: SourceSpec = serde_json::from_value(json!({"id":"side","role":"design","provenance":"synthetic",
            "confidence":"high","camera":{"view":"side"},
            "regions":{"image":"indexed.png","labels":{"a":{"color":[183,54,19],"regions":["a"]},
            "b":{"color":[25,76,123],"regions":["b"]}}}})).unwrap();
        let reference = load_reference(&dir, &spec, Path::new("indexed.png")).unwrap();
        assert_eq!(reference.mode, "alpha");
        assert_eq!(reference.fg, [false, true, true]);
        // Labels use straight stored RGB; transparency controls the source
        // mask, not the color lookup. Only the annotation canvas uses white.
        assert_eq!(reference.labels.unwrap(), [0, 1, -1]);
        // Both files are normal images, but the label grid must align with the source.
        Image::new(2, 2, [255;3]).save(&dir.join("wrong-region.png")).unwrap();
        let mut wrong = spec.clone();
        wrong.regions.as_mut().unwrap().image = "wrong-region.png".into();
        let err = format!("{:#}", load_reference(&dir, &wrong, Path::new("indexed.png")).err().unwrap());
        assert!(err.contains("source side: region image") && err.contains("wrong-region.png")
            && err.contains("reference dimensions 3x1") && err.contains("PNG dimensions [2, 2]"), "{err}");
        std::fs::remove_file(dir.join("wrong-region.png")).unwrap();
        std::fs::remove_file(dir.join("indexed.png")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn distance_transform_matches_brute_force() {
        let (w, h) = (13, 9);
        let site: Vec<bool> = (0..w * h).map(|i| i % 17 == 3 || i == 50).collect();
        let d = edt(w, h, &site);
        for i in 0..w * h {
            let b = (0..w * h).filter(|&j| site[j]).map(|j| ((i % w) as f64 - (j % w) as f64).powi(2) + ((i / w) as f64 - (j / w) as f64).powi(2)).fold(f64::INFINITY, f64::min);
            assert_eq!(d[i], b, "pixel {i}");
        }
    }

    #[test]
    fn holes_skip_background_that_reaches_the_edge() {
        let (w, h) = (7, 7);
        let mut m = vec![false; w * h];
        for y in 1..6 { for x in 1..6 { m[y * w + x] = true; } }
        m[3 * w + 3] = false;
        m[w + 3] = false; // a notch from the top edge row 1, reaching row 0
        let hs = holes(w, h, &m);
        assert_eq!(hs, vec![vec![3 * w + 3]]);
    }

    #[test]
    fn transforms_follow_the_inspection_cameras() {
        let p = [2.0, 3.0, 4.0];
        for v in ["side", "front", "top"] {
            let t = Transform::new(v, false, 1.0, [0.0; 2]).unwrap();
            assert_eq!(t.screen(p), crate::silhouette::projection(v).unwrap()(p), "{v}");
        }
        let t = Transform::new("side", true, 10.0, [5.0, 6.0]).unwrap();
        assert_eq!(t.pixel(p), [45.0, -24.0]);
        assert_eq!(t.world_delta([10.0, -10.0]), BTreeMap::from([("y", 1.0), ("z", 1.0)]));
    }
}

#[cfg(test)]
mod manifest_file_help_tests {
    use super::*;

    #[test]
    fn documented_manifest_example_is_accepted_by_actual_manifest_reader() -> Result<()> {
        let folder=gb_core::file_access::ScratchDir::new(&std::env::temp_dir())?;
        let path=folder.path().join("manifest.json");
        gb_core::file_access::write_data(&path, MANIFEST_EXAMPLE)?;
        let (m,_,_)=load_manifest(&path)?;
        assert_eq!(m.sources.len(),1);
        assert_eq!(m.sources[0].camera.projection,"orthographic");
        assert_eq!(m.sources[0].pose,json!("rest"));
        assert_eq!(m.sources[0].calibration.as_ref().unwrap().scale,200.);
        let mut invalid: Value=serde_json::from_str(MANIFEST_EXAMPLE)?;
        invalid["sources"][0]["role"]=json!("proxy");
        invalid["sources"][0]["approved"]=json!(true);
        gb_core::file_access::write_data(&path, serde_json::to_vec(&invalid)?)?;
        assert!(load_manifest(&path).is_err());
        for (name,section) in file_help("reference lock") {
            assert!(section.len()<4000,"{name}");
        }
        assert!(file_help("unrelated").is_empty());
        Ok(())
    }
}

// BEGIN RESULT FACTS
/// Field meanings for the command’s emitted report.
pub(crate) fn result_facts(command: &str) -> &'static [(&'static str, &'static str)] {
    match command {
        "reference compare" | "reference propose" => &[
            ("iou", "Foreground intersection/union fraction; 1 is complete overlap, null without a union."),
            ("contourP95", "Contour 95th percentile distance normalized by locked span; saved under contour.p95 for the comparison."),
            ("gapOpened", "A model silhouette hole of at least 12 pixels, entirely within valid comparison area and at least 50% filled by reference foreground. Includes areaPx (pixels), covered fraction, bounds, center in pixels and nearby region."),
            ("owner", "Attributed model regions, recipe-instance JSON Pointers, up to eight matching bone names and mapped sculpt-operation IDs/paths. With GLB-only input, recipe pointers are unavailable."),
            ("suggest", "Numeric recipe controls associated with a shape or gap discrepancy: JSON Pointer, current value and search bounds (same units as field). Uses declared design limits or default ±25% of nonzero value, ±0.05 at zero. Candidate variables, not a validated correction."),
        ],
        _ => &[],
    }
}
// END RESULT FACTS
