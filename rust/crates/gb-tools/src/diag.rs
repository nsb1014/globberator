//! Threshold-free diagnostics: interpenetration, stretch and pinch on the
//! deformed mesh, LOD silhouette difference, and proportion ratios. They help
//! locate a problem already seen in a render; none of them passes or fails.
use gb_core::math::*;
use crate::deformations::Rules;
use gb_game::{bvh::Bvh, lod::Lod};
use gb_motion::{posed_skin, Clip};
use gb_rig::Asset;
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

fn r(v: f64) -> f64 { round_dp(v, 4) }

/// Bone with the largest weight on each vertex.
pub(crate) fn dominant_bone(asset: &Asset) -> Vec<usize> {
    (0..asset.vertex_count()).map(|v| {
        let mut best = (0usize, -1f32);
        for k in 0..4 { let w = asset.skin_weight[4 * v + k]; if w > best.1 { best = (asset.skin_index[4 * v + k] as usize, w); } }
        best.0
    }).collect()
}

/// The bone each vertex is grown to: what holds most of it, with what the glides took given back to
/// the bones of the body that they took it from. How far a limb may slide says nothing of that.
fn grown_to(asset: &Asset) -> Vec<usize> {
    let mut owner = dominant_bone(asset);
    for lent in asset.lent.chunk_by(|a, b| a.vertex == b.vertex) {
        let v = lent[0].vertex as usize;
        let mut held: Vec<(usize, f32)> = vec![];
        let mut put = |b: usize, w: f32| match held.iter_mut().find(|h| h.0 == b) { Some(h) => h.1 += w, None => held.push((b, w)) };
        for k in 4 * v..4 * v + 4 {
            let (b, w) = (asset.skin_index[k], asset.skin_weight[k]);
            let from: Vec<_> = lent.iter().filter(|l| l.to == b).collect();
            let all: f32 = from.iter().map(|l| l.part).sum();
            if all > 0.0 { for l in from { put(l.from as usize, w * l.part / all); } } else { put(b as usize, w); }
        }
        if let Some(most) = held.iter().max_by(|a, b| a.1.total_cmp(&b.1)) { owner[v] = most.0; }
    }
    owner
}

pub(crate) fn edges(indices: &[u32]) -> Vec<(u32, u32)> {
    let mut e: Vec<(u32, u32)> = indices.chunks_exact(3).flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).map(|(a, b)| (a.min(b), a.max(b))).collect();
    e.sort_unstable();
    e.dedup();
    e
}

fn dist(p: &[f32], a: u32, b: u32) -> f64 {
    let (a, b) = (3 * a as usize, 3 * b as usize);
    let d = [p[a] - p[b], p[a + 1] - p[b + 1], p[a + 2] - p[b + 2]];
    ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f64).sqrt()
}

/// Vertices inside the surface: a ray along the vertex normal whose nearest
/// hit is a back face (leaving a volume) starts inside that volume.
pub(crate) fn inside_set(bvh: &Bvh, positions: &[f32], normals: &[f32], height: f64) -> Vec<bool> {
    let eps = height * 1e-4;
    (0..positions.len() / 3).into_par_iter().map(|v| {
        let p = vtx(positions, v);
        let n = norm(vtx(normals, v));
        match bvh.raycast(add(p, scale(n, eps)), n, 0.0, height) {
            Some(h) => { let f = bvh.face(h.face); !f.contains(&(v as u32)) && dot(face_normal(positions, f), n) > 0.0 }
            None => false,
        }
    }).collect()
}

fn vtx(a: &[f32], v: usize) -> V3 { [a[3 * v] as f64, a[3 * v + 1] as f64, a[3 * v + 2] as f64] }
fn face_normal(p: &[f32], f: [u32; 3]) -> V3 { let (a, b, c) = (vtx(p, f[0] as usize), vtx(p, f[1] as usize), vtx(p, f[2] as usize)); cross(sub(b, a), sub(c, a)) }

/// Depth estimate for a buried vertex: the nearest exit (back-face hit) over
/// six directions around its normal, and the bone owning that surface.
fn depth_estimate(bvh: &Bvh, positions: &[f32], normals: &[f32], owner: &[usize], v: usize, height: f64) -> Option<(f64, usize)> {
    let p = vtx(positions, v);
    let n = norm(vtx(normals, v));
    let t1 = norm(if n[0].abs() < 0.9 { cross(n, [1.0, 0.0, 0.0]) } else { cross(n, [0.0, 1.0, 0.0]) });
    let t2 = cross(n, t1);
    let mut best: Option<(f64, usize)> = None;
    for d in [n, scale(n, -1.0), t1, scale(t1, -1.0), t2, scale(t2, -1.0)] {
        let Some(h) = bvh.raycast(p, d, height * 1e-4, height) else { continue };
        let f = bvh.face(h.face);
        if f.contains(&(v as u32)) || dot(face_normal(positions, f), d) <= 0.0 { continue; }
        if best.map_or(true, |b| h.t < b.0) { best = Some((h.t, owner[f[0] as usize])); }
    }
    best
}

/// The existing uniform grid represents the clip's intervals. One-shots
/// also need their final pose, which is a moment, not another interval.
/// A loop's endpoint is its duplicate seam; do not sample it twice.
fn review_moments(c: &Clip, intervals: usize) -> impl Iterator<Item = (f64, bool)> + '_ {
    (0..intervals).map(move |i| (c.duration * i as f64 / intervals as f64, true))
        .chain((c.report["loop"] == false && c.duration > 0.).then_some((c.duration, false)))
}

/// Interpenetration and stretch/pinch on the regular grid, plus the
/// final pose of each nonlooping clip.
pub fn deformation(asset: &Asset, clips: &[Clip], frames: usize) -> Value {
    let owner = dominant_bone(asset);
    let name = |b: usize| asset.bones[b].name.clone();
    let (lo, hi) = gb_rig::asset::bounds_of(&asset.positions);
    let height = (hi[1] - lo[1]).max(1e-9);
    let es = edges(&asset.indices);
    let rest_len: Vec<f64> = es.iter().map(|&(a, b)| dist(&asset.positions, a, b)).collect();
    // Ignore very short edges: a tiny absolute change gives a meaningless ratio.
    let min_len = { let mut l = rest_len.clone(); l.sort_by(f64::total_cmp); l[l.len() / 2] * 0.25 };
    // Vertices inside the surface at rest are parts embedded by design (eyes, ear roots).
    let rest_inside = inside_set(&Bvh::new(&asset.positions, &asset.indices), &asset.positions, &asset.normals, height);
    let embedded = rest_inside.iter().filter(|&&x| x).count();
    let mut per_clip: BTreeMap<String, Value> = BTreeMap::new();
    for c in clips {
        let mut entry = json!({"maxStretch": {"ratio": 1.0}, "maxPinch": {"ratio": 1.0}, "interpenetration": {"vertices": 0}});
        for (t, _) in review_moments(c, frames) {
            let (pos, nrm) = posed_skin(asset, Some(c), t);
            let (mut smax, mut smin) = ((1.0f64, 0usize), (1.0f64, 0usize));
            for (k, &(a, b)) in es.iter().enumerate() {
                if rest_len[k] < min_len { continue; }
                let ratio = dist(&pos, a, b) / rest_len[k];
                if ratio > smax.0 { smax = (ratio, k); }
                if ratio < smin.0 { smin = (ratio, k); }
            }
            if smax.0 > entry["maxStretch"]["ratio"].as_f64().unwrap() { entry["maxStretch"] = json!({"ratio": r(smax.0), "time": r(t), "bone": name(owner[es[smax.1].0 as usize])}); }
            if smin.0 < entry["maxPinch"]["ratio"].as_f64().unwrap() { entry["maxPinch"] = json!({"ratio": r(smin.0), "time": r(t), "bone": name(owner[es[smin.1].0 as usize])}); }
            // Newly buried vertices (not inside at rest).
            let bvh = Bvh::new(&pos, &asset.indices);
            let inside = inside_set(&bvh, &pos, &nrm, height);
            let fresh: Vec<usize> = (0..inside.len()).filter(|&v| inside[v] && !rest_inside[v]).collect();
            if fresh.len() as u64 > entry["interpenetration"]["vertices"].as_u64().unwrap() {
                let depths: Vec<(usize, Option<(f64, usize)>)> = fresh.par_iter().map(|&v| (v, depth_estimate(&bvh, &pos, &nrm, &owner, v, height))).collect();
                let mut pairs: HashMap<(usize, usize), (f64, usize)> = HashMap::new();
                let mut deepest = 0f64;
                for (v, d) in &depths {
                    let Some((d, into)) = d else { continue };
                    deepest = deepest.max(*d);
                    let e = pairs.entry((owner[*v], *into)).or_insert((0.0, 0));
                    e.0 = e.0.max(*d);
                    e.1 += 1;
                }
                let mut worst: Vec<((usize, usize), (f64, usize))> = pairs.into_iter().collect();
                worst.sort_by(|x, y| y.1 .0.total_cmp(&x.1 .0).then(x.0.cmp(&y.0)));
                worst.truncate(5);
                entry["interpenetration"] = json!({"vertices": fresh.len(), "time": r(t), "depthEstimate": r(deepest), "depthOfHeight": r(deepest / height),
                    "worst": worst.iter().map(|((a, b), (d, n))| json!({"bone": name(*a), "into": name(*b), "vertices": n, "depthEstimate": r(*d)})).collect::<Vec<_>>()});
            }
        }
        entry["frames"] = json!(review_moments(c, frames).count());
        entry["sampleIntervals"] = json!(frames);
        per_clip.insert(c.name.clone(), entry);
    }
    json!({"framesPerClip": frames, "embeddedAtRest": embedded, "clips": per_clip,
           "note": "Stretch/pinch: deformed/rest edge length (edges under a quarter of the median ignored). framesPerClip is the regular grid size; each nonlooping clip also samples its end. Interpenetration: vertices that move inside the surface during the clip (embedded-at-rest parts excluded); depth estimated as the nearest exit over six directions, in the asset's units (metres in a build)."})
}

/// The dense clip diagnostics are sampled measurements, not a proof of
/// clearance on every exported tier. Keep full sample times in the saved
/// report; callers can present the short line without another check.
/// Inspect measures strain on baked keys without the six-moment summary.
pub(crate) fn review_coverage(asset: &Asset, clips: &[Clip], clipping: &Value,
                              deformation: &Value, inspect_strain: bool) -> (String, Value) {
    let mut totals = [0usize; 3];
    let mut rows = Vec::new();
    for c in clips {
        let times = |by: &Value| by["clips"][&c.name]["sampleIntervals"].as_u64()
            .map(|n| review_moments(c, n as usize).map(|(t, _)| t).collect::<Vec<_>>());
        let levels = clipping["clips"][&c.name]["exportedReview"]["coverage"].as_array();
        let overlap = levels.and_then(|l| l.first()).and_then(|l| l["times"].as_array())
            .map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).or_else(|| times(clipping));
        let stretch = times(deformation);
        let keys = (inspect_strain || stretch.is_some()).then(|| c.times.clone());
        totals[0] += overlap.as_ref().map_or(0, Vec::len);
        totals[1] += stretch.as_ref().map_or(0, Vec::len);
        totals[2] += keys.as_ref().map_or(0, Vec::len);
        let mut row = json!({"clip":c.name,"duration":c.duration,"loop":c.report["loop"],
            "overlapTimes":overlap,"stretchSummaryTimes":stretch,"strainKeyTimes":keys});
        if let Some(levels) = levels {
            row["overlapLevels"] = json!(levels);
            if inspect_strain {
                row["denseGroundFoldTimes"]=clipping["clips"][&c.name]["denseObservedTimes"].clone();
            }
        }
        rows.push(row);
    }
    let names = clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
    let count = |n: usize| if n == 0 { "not sampled".to_string() } else { format!("{n} moments") };
    let exported = rows.iter().any(|r| r["overlapLevels"].is_array());
    let line = if clips.is_empty() {
        "Clip overlap and stretch not measured (no clips built); rest and exported detail-level collisions not measured here.".to_string()
    } else if exported {
        format!("Exported overlap ({names}): LOD0 {} (keys), lower levels only LOD0 peaks; dense stretch summary {}, strain {}. Rest intersections and between samples not tested.",
            count(totals[0]), count(totals[1]), count(totals[2]))
    } else {
        format!("Full-detail body before export ({names}): overlap: {}; stretch summary: {}; skin strain: {} (counts may share times). Not measured here: rest or exported detail-level collisions, or between samples.",
            count(totals[0]), count(totals[1]), count(totals[2]))
    };
    let mut detail = json!({"mesh":{"kind":"dense before LOD reduction" ,"vertices":asset.vertex_count(),
        "triangles":asset.indices.len()/3}, "clips":rows, "notExamined":[
        "intersections on exported detail levels",
        "independent intersections already present at rest or already-buried vertices worsening",
        "joint/fused overlap is counted but not a collision event; ordinary collision needs three confirmed vertices and qualifying median depth",
        "triangle crossings without qualifying vertices, and motion between sampled times"]});
    if exported {
        detail["overlapMesh"] = json!("actual exported GLB; per-tier identity and moments in overlapLevels");
        detail["notExamined"] = json!(["independent intersections already present at rest (only newly buried points count)",
            "lower detail levels except at LOD0 overlap peaks", "between sampled times", "seat folds are not ordinary overlap"]);
    }
    (line, detail)
}

/// Orthographic coverage mask of a mesh on two axes, inside `lo..hi`.
fn mask(pos: &[f32], idx: &[u32], ax: (usize, usize), lo: [f64; 2], hi: [f64; 2], n: usize) -> Vec<bool> {
    let mut m = vec![false; n * n];
    let s = [n as f64 / (hi[0] - lo[0]), n as f64 / (hi[1] - lo[1])];
    let p = |i: u32| { let i = 3 * i as usize; [(pos[i + ax.0] as f64 - lo[0]) * s[0], (hi[1] - pos[i + ax.1] as f64) * s[1]] };
    for t in idx.chunks_exact(3) {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-12 { continue; }
        let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
        let x1 = (a[0].max(b[0]).max(c[0]).ceil().max(0.0) as usize).min(n);
        let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
        let y1 = (a[1].max(b[1]).max(c[1]).ceil().max(0.0) as usize).min(n);
        for y in y0..y1 { for x in x0..x1 {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
            let w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
            if w0 >= 0.0 && w1 >= 0.0 && w0 + w1 <= 1.0 { m[y * n + x] = true; }
        } }
    }
    m
}

/// Silhouette difference of each LOD against LOD0 (rest pose), side/front/top,
/// as the share of LOD0's silhouette area that differs.
pub fn lod_silhouettes(lods: &[Lod]) -> Value {
    const N: usize = 384;
    if lods.is_empty() { return Value::Null; }
    let (lo, hi) = gb_rig::asset::bounds_of(&lods[0].positions);
    let views = [("side", (2usize, 1usize)), ("front", (0, 1)), ("top", (0, 2))];
    let out: Vec<Value> = lods.iter().enumerate().skip(1).map(|(i, l)| {
        let mut v = serde_json::Map::new();
        for (name, ax) in views {
            let pad = 0.03 * (hi[ax.0] - lo[ax.0]).max(hi[ax.1] - lo[ax.1]);
            let (l0, h0) = ([lo[ax.0] - pad, lo[ax.1] - pad], [hi[ax.0] + pad, hi[ax.1] + pad]);
            let a = mask(&lods[0].positions, &lods[0].indices, ax, l0, h0, N);
            let b = mask(&l.positions, &l.indices, ax, l0, h0, N);
            let area = a.iter().filter(|&&x| x).count().max(1);
            let diff = a.iter().zip(&b).filter(|(x, y)| x != y).count();
            v.insert(name.into(), json!(r(diff as f64 / area as f64)));
        }
        json!({"lod": i, "triangles": l.indices.len() / 3, "silhouetteDifference": v})
    }).collect();
    json!({"resolution": N, "lods": out, "note": "Share of LOD0's silhouette area that differs, per view."})
}

/// An observed extent from actual finite rest vertices. An empty region has no
/// measured bounds, not a made-up box at the origin.
struct RestBounds { lo: V3, hi: V3, count: usize }
impl Default for RestBounds {
    fn default() -> Self { Self { lo: [f64::INFINITY; 3], hi: [f64::NEG_INFINITY; 3], count: 0 } }
}
impl RestBounds {
    fn add(&mut self, p: V3) {
        if !p.iter().all(|x| x.is_finite()) { return; }
        self.count += 1;
        for k in 0..3 { self.lo[k] = self.lo[k].min(p[k]); self.hi[k] = self.hi[k].max(p[k]); }
    }
    fn row(&self) -> Value {
        if self.count == 0 { json!({"count":0,"bounds":null,"span":null}) }
        else { json!({"count":self.count,"bounds":{"min":self.lo,"max":self.hi},"span":sub(self.hi,self.lo)}) }
    }
}

/// Target-free measurements in grounded, *unscaled* recipe rest coordinates.
/// The region labels are exactly those assigned to the exported source skin,
/// not names guessed from bone dominance, sector, or locomotion role.
fn rest_observations(asset: &Asset) -> Value {
    let mut whole = RestBounds::default();
    let mut regions: Vec<_> = asset.regions.iter().map(|_| RestBounds::default()).collect();
    let mut unassigned = 0usize;
    for (i, p) in asset.positions.chunks_exact(3).enumerate() {
        let p = [p[0] as f64, p[1] as f64, p[2] as f64];
        whole.add(p);
        if let Some(region) = asset.region.get(i).and_then(|&v| regions.get_mut(v as usize)) { region.add(p); }
        else { unassigned += 1; }
    }
    let by_region: BTreeMap<_, _> = asset.regions.iter().zip(regions).map(|(id, b)| (id, b.row())).collect();
    let mut limbs = BTreeMap::new();
    for (id, l) in &asset.layout.limbs {
        // Actual rest heads include auto-centering, sculpt/cage and explicit
        // pivot changes; constructor-space joints may precede those edits.
        let mut missing = vec![];
        let joints: Vec<_> = l.bones.iter().filter_map(|name| {
            match asset.bone(name) {
                Some(b) => Some(b.rest),
                None => { missing.push(name); None }
            }
        }).collect();
        let mut row = json!({"uid": l.uid, "role": l.role, "side": if l.suffix.is_empty() {"C"} else {l.suffix.trim_start_matches('_')},
            "parentBone":l.parent_bone,"jointNames":l.bones,"tipBone":l.tip_bone,
            "region":asset.regions.iter().find(|r| *r == id)});
        if !missing.is_empty() || joints.is_empty() {
            row["missingBones"] = json!(missing);
            row["jointPoints"] = Value::Null;
            row["jointBounds"] = Value::Null;
            row["segmentLengths"] = Value::Null;
            row["chainLength"] = Value::Null;
            row["endToEnd"] = Value::Null;
        } else {
            let mut bounds = RestBounds::default();
            for &p in &joints { bounds.add(p); }
            let segments: Vec<_> = joints.windows(2).map(|w| len(sub(w[1],w[0]))).collect();
            row["jointPoints"] = json!(joints);
            row["jointBounds"] = bounds.row();
            row["segmentLengths"] = json!(segments);
            row["chainLength"] = json!(segments.iter().sum::<f64>());
            row["endToEnd"] = json!(len(sub(*joints.last().unwrap(),joints[0])));
        }
        limbs.insert(id, row);
    }
    json!({"frame":"grounded dense rest, XYZ recipe axes (Y up)","units":"recipe units before export scale",
        "whole":whole.row(),"regions":by_region,"unassignedVertices":unassigned,"limbs":limbs,
        "note":"Bounds enclose assigned dense rest vertices, not theoretical primitives or local anatomical axes. Limb points/lengths use actual rest bone heads, excluding the girdle and separate tip bones; no targets or checks are inferred."})
}

/// Report universal rest measurements and the historical Z-span ratios.
/// Existing named ratio locks retain their original definition: no new
/// normalization inferred from anatomy or from the longest axis.
pub fn proportions(asset: &Asset) -> Value {
    let observations = rest_observations(asset);
    let owner = dominant_bone(asset);
    let lay = &asset.layout;
    let trunk_names = &lay.trunk.names;
    let is_neck = |n: &str| n.contains("neck");
    let head_name = trunk_names.iter().rev().find(|n| n.contains("head")).cloned();
    let body: Vec<usize> = trunk_names.iter().filter(|n| !is_neck(n) && Some(*n) != head_name.as_ref()).filter_map(|n| asset.bone_index.get(n).map(|&i| i as usize)).collect();
    let extent = |bones: &dyn Fn(usize) -> bool| -> Option<(V3, V3)> {
        let mut bounds = RestBounds::default();
        for (v, &b) in owner.iter().enumerate() {
            if bones(b) { bounds.add(vtx(&asset.positions,v)); }
        }
        (bounds.count > 0).then_some((bounds.lo,bounds.hi))
    };
    let trunk = extent(&|b| body.contains(&b));
    let length = trunk.map(|(lo,hi)| hi[2]-lo[2]).filter(|v| *v > 1e-9);
    let ground = observations["whole"]["bounds"]["min"][1].as_f64();
    let mut out = serde_json::Map::new();
    let mut unavailable = serde_json::Map::new();
    let baseline_reason = if trunk.is_none() { "no trunk vertices" } else { "zero trunk Z extent" };
    let mut put = |k: &str, v: f64, how: &str| {
        out.insert(k.into(), json!({"ratio":length.map(|d|r(v/d)), "span":r(v),"measure":how}));
    };
    if let (Some((blo,bhi)),Some(ground)) = (trunk,ground) {
        put("withers_height",bhi[1]-ground,"ground to top of trunk");
        put("body_depth",bhi[1]-blo[1],"top to bottom of trunk");
        if let Some(h) = head_name.as_ref().and_then(|n| asset.bone_index.get(n)) {
            if let Some((lo,hi)) = extent(&|b|b == *h) { put("head_length",hi[2]-lo[2],"back of skull to nose tip"); }
        }
        let neck: Vec<usize> = trunk_names.iter().filter(|n| is_neck(n)).filter_map(|n| asset.bone_index.get(n).copied()).collect();
        if let (Some(first),Some(h)) = (neck.first(),head_name.as_ref().and_then(|n|asset.bone_index.get(n))) {
            put("neck_length",len(sub(asset.bones[*h].rest,asset.bones[*first].rest)),"neck base to skull joint");
        }
        // Keep the historical nonnegative-side representative for ordinary
        // single mirrored pairs. A repeated role had no unique measurement.
        // Never silently choose the last instance or reinterpret a locked key.
        for role in ["foreleg","hindleg","tail"] {
            let instances: Vec<_> = lay.limbs.iter().filter(|(_,l)|l.role==role && (role=="tail" || l.side>=0.)).collect();
            if instances.len() > 1 {
                let ids: Vec<_> = instances.iter().map(|(id,_)|id).collect();
                for suffix in if role=="tail" { &["length"][..] } else { &["height","length"][..] } {
                    unavailable.insert(format!("{role}_{suffix}"),json!({"reason":"ambiguous legacy role alias; use an explicit bone pair or observations.limbs","instances":ids}));
                }
            } else if let Some((_,l))=instances.first() {
                // Preserve the old locked recipe-space constructor joint
                // spans, including its original height convention. The
                // generic measurements above use actual grounded pivots.
                let joints=&l.joints;
                if role!="tail" { if let Some(j)=joints.first() { put(&format!("{role}_height"),j[1]-ground,"ground to shoulder/hip joint"); } }
                put(&format!("{role}_length"),joints.windows(2).map(|w|len(sub(w[1],w[0]))).sum(),if role=="tail" {"sum of tail segments"} else {"sum of leg segments"});
            }
        }
        let ear: Vec<usize> = asset.bones.iter().enumerate().filter(|(_,b)|b.name.starts_with("ear")&&!b.name.ends_with("_R")).map(|(i,_)|i).collect();
        if let Some((lo,hi))=extent(&|b|ear.contains(&b)) {
            put("ear_length",(0..3).map(|k|hi[k]-lo[k]).fold(0.,f64::max),"longest extent of one ear");
        }
    }
    if length.is_none() {
        for k in out.keys() { unavailable.entry(k.clone()).or_insert_with(||json!({"reason":baseline_reason})); }
    }
    json!({"observations":observations,"bodyLength":length.map(r),"ratios":out,"unavailableRatios":unavailable,
        "legacyBaseline":{"axis":"z","measure":"Z extent of skin dominated by trunk bones excluding neck and head","span":length,"unavailable":length.is_none().then_some(baseline_reason)},
        "note":"Observations are target-free. Legacy ratios are span / measured trunk Z extent (not longest-axis length). Use the same legacy spans for existing locks; compare arbitrary forms with actual bounds, joints or explicit bone-pair landmarks. No thresholds."})
}

/// The bone hierarchy at rest: ancestor chains, heads and tails.
pub(crate) struct Skeleton { chains: Vec<Vec<usize>>, heads: Vec<V3>, tails: Vec<V3> }

impl Skeleton {
    pub(crate) fn new(asset: &Asset) -> Self {
        let nb = asset.bones.len();
        let chains: Vec<Vec<usize>> = (0..nb).map(|mut b| { let mut c = vec![b]; while let Some(p) = asset.bones[b].parent { c.push(p); b = p; } c }).collect();
        let heads: Vec<V3> = asset.bones.iter().map(|b| b.rest).collect();
        // A bone ends at its first child; a leaf continues its parent's direction a little.
        let tails = (0..nb).map(|b| match (0..nb).find(|&c| asset.bones[c].parent == Some(b)) {
            Some(c) => heads[c],
            None => match asset.bones[b].parent { Some(p) => add(heads[b], scale(sub(heads[b], heads[p]), 0.25)), None => heads[b] },
        }).collect();
        Skeleton { chains, heads, tails }
    }
    /// Links between two bones through their common ancestor.
    pub(crate) fn dist(&self, a: usize, b: usize) -> usize {
        for (i, x) in self.chains[a].iter().enumerate() { if let Some(j) = self.chains[b].iter().position(|y| y == x) { return i + j; } }
        usize::MAX
    }
    /// Joints on the path between two bones (bone heads, common ancestor included).
    fn path_heads(&self, a: usize, b: usize) -> Vec<V3> {
        for (i, x) in self.chains[a].iter().enumerate() {
            if let Some(j) = self.chains[b].iter().position(|y| y == x) {
                return self.chains[a][..=i].iter().chain(&self.chains[b][..j]).map(|&k| self.heads[k]).collect();
            }
        }
        vec![]
    }
}

/// Where each bone ends: its first child's head; a bone with no child ends
/// where its own skin ends along its direction.
fn bone_tails(asset: &Asset, owner: &[usize], sk: &Skeleton) -> Vec<V3> {
    let nb = asset.bones.len();
    let mut tails = sk.tails.clone();
    for b in 0..nb {
        if (0..nb).any(|c| asset.bones[c].parent == Some(b)) { continue; }
        let Some(p) = asset.bones[b].parent else { continue };
        let d = norm(sub(sk.heads[b], sk.heads[p]));
        let ext = (0..owner.len()).filter(|&v| owner[v] == b).map(|v| dot(sub(vtx(&asset.positions, v), sk.heads[b]), d)).fold(0.0, f64::max);
        if ext > 0.0 { tails[b] = add(sk.heads[b], scale(d, ext)); }
    }
    tails
}

/// Rest heads and tails of every bone, and the dominant bone of each vertex.
pub fn bone_frames(asset: &Asset) -> (Vec<V3>, Vec<V3>, Vec<usize>) {
    let owner = dominant_bone(asset);
    let sk = Skeleton::new(asset);
    let tails = bone_tails(asset, &owner, &sk);
    (sk.heads.clone(), tails, owner)
}

/// Uids of the recipe's appendages: every limb, and every part that owns a
/// bone (ears, horns, antennae, tufts, chained parts) except body sections: a
/// part mounted on the spine that other parts are mounted `on` (a head or
/// skull carrying ears and horns).
pub fn appendages(recipe: &gb_core::Recipe, asset: &Asset) -> Vec<String> {
    // Each piece of a row moves on its own.
    let expanded = recipe.expanded();
    let recipe = expanded.as_deref().unwrap_or(recipe);
    let parts = recipe.parts();
    let owns = |u: &str| asset.bones.iter().any(|b| b.name == u || b.name.starts_with(&format!("{u}_")));
    let section = |p: &Value| p["on"].is_null() && p["onLimb"].is_null() && !p["params"]["chain"].is_array()
        && parts.iter().any(|q| q["on"].as_str() == p["uid"].as_str());
    recipe.limbs().iter().filter_map(|x| x["uid"].as_str().map(String::from))
        .chain(parts.iter().filter(|p| !section(p)).filter_map(|p| p["uid"].as_str()).filter(|u| owns(u)).map(String::from))
        .collect()
}

/// Where the rest pose fuses an appendage to something it should stand clear
/// of. Appendages are the recipe's limbs (legs, arms, wings, fins, tails) and
/// bone-owning parts other than the head (`appendages`); each bone named
/// `UID` or `UID_...` under an appendage's root belongs to it. An appendage may share skin with the body or another appendage only
/// around its root: by default the first third of its first bone (a shoulder, a
/// hip, a fin along its base, a tail where it leaves the rump). Skin shared
/// further out (an arm along the flank, an elbow on the chest, wings lying on
/// each other) is fusion: the clay merged them at rest and skinning will drag
/// one with the other. Where the animal's limb stands free, the fix is a rest
/// pose with it spread clear; where its upper limb lies inside the body, the
/// limb's `rootReach` declares how far (the root then reaches that far along
/// the first bone, for clay, skin and this check alike). Reported per bone pair with
/// the seam's vertex count, its reach from the appendage root, where it is, and how far
/// out along the limb it joins against how far it is meant to.
pub fn rest_fusion(asset: &Asset, appendages: &[String]) -> Value {
    rest_fusion_scaled(asset, appendages, 1.0)
}

/// The layout remains in recipe units even when the export mesh is in metres.
pub fn rest_fusion_scaled(asset: &Asset, appendages: &[String], units_per_recipe_unit: f64) -> Value {
    let owner = grown_to(asset);
    // The extra bone a glide moves lies on the limb's own root. Its name starts like the limb's,
    // but it is no part of it.
    let carries: Vec<bool> = asset.bones.iter().map(|b| asset.layout.glides.iter().any(|g| g.carrier == b.name)).collect();
    let sk = Skeleton::new(asset);
    let nb = asset.bones.len();
    let (lo, hi) = gb_rig::asset::bounds_of(&asset.positions);
    let height = (hi[1] - lo[1]).max(1e-9);
    // Appendage root of each bone: climb while the parent carries the same uid
    // (the longest uid that names the bone, or that it starts with).
    let prefix = |b: usize| {
        let n = &asset.bones[b].name;
        // A limb's girdle is body: it lies inside the trunk by design.
        if gb_parts::limb::is_girdle(n) || carries[b] { return None; }
        appendages.iter().filter(|u| n == *u || n.starts_with(&format!("{u}_"))).max_by_key(|u| u.len())
            .filter(|u| !asset.layout.continuous.contains(u.as_str())).cloned()
    };
    let own_root = |b: usize| -> Option<usize> {
        let pf = prefix(b)?;
        let mut r = b;
        while let Some(p) = asset.bones[r].parent { if prefix(p).as_ref() == Some(&pf) { r = p; } else { break; } }
        Some(r)
    };
    // A part mounted on an appendage (a tuft on a tail, a claw on a paw) is part
    // of the outermost appendage it hangs from.
    let root: Vec<Option<usize>> = (0..nb).map(|b| sk.chains[b].iter().filter_map(|&a| own_root(a)).last()).collect();
    let tails = bone_tails(asset, &owner, &sk);
    // The root reaches as far along the first bone as the clay joins it to
    // the body (`rootReach`, a third by default): the same rule as clay and skin.
    let joins: HashMap<_, _> = asset.layout.join_bones.iter().zip(&asset.layout.joins).collect();
    // How far out along the first bone a point is, and how far out the skin may join.
    let along = |rt: usize, p: V3| -> (f64, f64) {
        if let Some(j) = joins.get(&asset.bones[rt].name) {
            // Use the actual clay axis, including single-bone parts and roots
            // whose skin pivot moved after meshing. Ground is already scaled.
            let root = add(scale(j.root, units_per_recipe_unit), [0.0, asset.ground, 0.0]);
            return (dot(sub(p, root), j.axis), j.reach * units_per_recipe_unit);
        }
        // A bone of no length has no direction, so nothing can be called near its root.
        let axis = sub(tails[rt], sk.heads[rt]);
        let l = len(axis);
        if l < 1e-9 { (len(sub(p, sk.heads[rt])), -1.0) } else { (dot(sub(p, sk.heads[rt]), axis) / l, l / 3.0) }
    };
    struct Seam { points: std::collections::BTreeSet<usize>, off: f64, at: V3, limb: usize }
    let mut seams: BTreeMap<(usize, usize), Seam> = BTreeMap::new();
    for (a, b) in edges(&asset.indices) {
        let (x, y) = (owner[a as usize], owner[b as usize]);
        if x == y || root[x] == root[y] { continue; }
        for v in [a as usize, b as usize] {
            let p = vtx(&asset.positions, v);
            if [root[x], root[y]].iter().flatten().any(|&rt| { let (out, may) = along(rt, p); out <= may }) { continue; }
            let (off, limb) = [root[x], root[y]].iter().flatten().map(|&rt| (len(sub(p, sk.heads[rt])), rt)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            let e = seams.entry((x.min(y), x.max(y))).or_insert(Seam { points: Default::default(), off: 0.0, at: p, limb });
            e.points.insert(v);
            if off > e.off { (e.off, e.at, e.limb) = (off, p, limb); }
        }
    }
    let mut out: Vec<Value> = seams.into_iter().filter(|(_, s)| s.points.len() >= 3).map(|((a, b), s)| {
        let (out, may) = along(s.limb, s.at);
        json!({
            "bone": asset.bones[a].name, "with": asset.bones[b].name, "vertices": s.points.len(),
            "reach": r(s.off), "reachOfHeight": r(s.off / height), "at": [r(s.at[0]), r(s.at[1]), r(s.at[2])],
            "joined": {"limb": asset.bones[s.limb].name, "out": r(out), "meant": r(may.max(0.0))},
        })
    }).collect();
    // Rounding absolute distances before sorting created scale-dependent ties.
    out.sort_by(|x, y| y["reachOfHeight"].as_f64().unwrap().total_cmp(&x["reachOfHeight"].as_f64().unwrap()));
    json!({"fused": out, "note": "An appendage (limb, wing, fin, tail, ear, horn, antenna or other boned part) sharing skin with the body or another appendage beyond its root, at rest; `at` is the farthest point of the seam from the appendage root. `joined` says how far out along the limb's first bone the skin is joined there, and how far it is meant to be. Where the animal's limb stands free there, pose it clear (spread from the body and from its neighbours) or slim the shapes that meet. Where the animal's upper limb really lies inside the body that far (a quadruped's upper arm or thigh, a bird's thigh, a flipper to the wrist), declare it: rootReach on the limb, out to where the limb comes free (describe --part chain)."})
}

/// Stricter inside test and depth for clipping. A vertex is inside only if the
/// nearest hit along its normal and along two rays tilted 35 degrees from it are
/// all back faces (one ray slipping through a crack between triangles cannot
/// flag it). Depth is the nearest exit over six directions, counting a direction
/// only when its nearest hit is a back face; the bone owns that face.
pub(crate) fn confirmed_depth(bvh: &Bvh, positions: &[f32], normals: &[f32], owner: &[usize], v: usize, height: f64) -> Option<(f64, usize)> {
    confirmed_hit(bvh, positions, normals, v, height).map(|(depth, hit)| (depth, owner[hit]))
}

/// Return an actual target vertex as well as the distance: its source region
/// identifies the part even when neighboring bones share skin weights.
fn confirmed_hit(bvh: &Bvh, positions: &[f32], normals: &[f32], v: usize, height: f64) -> Option<(f64, usize)> {
    let p = vtx(positions, v);
    let n = norm(vtx(normals, v));
    let t1 = norm(if n[0].abs() < 0.9 { cross(n, [1.0, 0.0, 0.0]) } else { cross(n, [0.0, 1.0, 0.0]) });
    let t2 = cross(n, t1);
    let eps = height * 1e-4;
    let first = |d: V3| -> Option<(f64, bool, usize)> {
        let h = bvh.raycast(add(p, scale(d, eps)), d, 0.0, height)?;
        let f = bvh.face(h.face);
        if f.contains(&(v as u32)) { return None; }
        Some((h.t, dot(face_normal(positions, f), d) > 0.0, f[0] as usize))
    };
    let (c, s) = (35f64.to_radians().cos(), 35f64.to_radians().sin());
    for d in [n, norm(add(scale(n, c), scale(t1, s))), norm(add(scale(n, c), scale(t2, -s)))] {
        if !matches!(first(d), Some((_, true, _))) { return None; }
    }
    let mut best: Option<(f64, usize)> = None;
    for d in [n, scale(n, -1.0), t1, scale(t1, -1.0), t2, scale(t2, -1.0)] {
        if let Some((t, true, b)) = first(d) { if best.map_or(true, |x| t < x.0) { best = Some((t, b)); } }
    }
    best
}

/// Private render evidence from the already selected peak group. It never
/// enters a check report, cache key, rule, threshold or finding selection.
#[derive(Clone,PartialEq,Eq)]
pub(crate) struct PeakVisual {
    pub vertices: Vec<usize>,
    pub target: Option<usize>,
}
pub(crate) type PeakVisuals = BTreeMap<(String, String, usize, u64), Option<PeakVisual>>;

// A declared and ordinary group can share an anchor and frame. Do not draw
// either group's sample cloud if their visual identities are ambiguous.
fn record_peak_visual(out: &mut PeakVisuals, key: (String,String,usize,u64), visual: &PeakVisual) {
    out.entry(key).and_modify(|old| {
        if old.as_ref()!=Some(visual) { *old=None; }
    }).or_insert_with(||Some(visual.clone()));
}

/// Keep the deepest qualifying frame together with the sample that
/// determined its depth. A one-vertex outlier cannot borrow another frame's count.
#[derive(Default)]
struct ClipEvent {
    from: f64,
    to: f64,
    time: f64,
    count: usize,
    median: f64,
    vertex: usize,
    deepest: f64,
    affected_share: f64,
    broad_samples: usize,
    separated_samples: usize,
    at_end: bool,
    samples: usize,
    visual: Option<Box<PeakVisual>>,
}

impl ClipEvent {
    fn observe(&mut self, t: f64, sorted: &[(f64, usize)], voxel: f64) -> bool {
        if sorted.len() < 3 { return false; }
        let (median, vertex) = sorted[sorted.len() / 2];
        if median < voxel { return false; }
        self.samples += 1;
        if self.count == 0 { self.from = t; }
        self.to = t;
        if (median, sorted.len()) > (self.median, self.count) {
            self.time = t;
            self.count = sorted.len();
            self.median = median;
            self.vertex = vertex;
            self.deepest = sorted.last().unwrap().0;
            return true;
        }
        false
    }
}

// Keep the strongest qualifying directed bone group; a large shallow
// patch must not mask a smaller deep patch in the same part pair. Pool only
// where skin ownership splits all groups below the three-vertex minimum.
fn representative<'a>(groups: &BTreeMap<(usize,usize),Vec<(f64,usize)>>, pooled: &'a [(f64,usize)], floor: f64) -> Vec<(f64,usize)> {
    groups.values().filter(|d| d.len() >= 3 && d[d.len()/2].0 >= floor)
        .max_by(|a,b| (a[a.len()/2].0,a.len()).partial_cmp(&(b[b.len()/2].0,b.len())).unwrap())
        .map_or_else(|| pooled.to_vec(), |d| d.clone())
}

// Region identity groups different directions and bones; if a single source
// region spans different limbs, preserve the actual unordered bone pair.
fn pair_key(x:usize,y:usize,a:usize,b:usize) -> (usize,usize,Option<(usize,usize)>) {
    (x.min(y),x.max(y),if x == y {Some((a.min(b),a.max(b)))} else {None})
}

/// Classified clipping per clip. Every vertex that moves inside the surface (or
/// below the floor) is sorted by what it went into:
/// - `joint`: its own bone, or a part at most three bones away with the vertex
///   (at rest) near a joint on the path between them, within 8% of the height
///   (a thigh folding into the hip and flank). Expected at a bend; only volume
///   loss matters.
/// - `fused`: any other part sharing skin with it at rest (an arm hanging
///   against the flank, overlapping wings). The rest pose fuses them.
/// - `collision`: a part it did not touch at rest (legs crossing, a hand into
///   a thigh, an arm into the head). The motion brings them together.
/// - `ground`: below the rest floor, on a part that does not stand on it.
/// Collision and ground are reported with the time span and the frame with
/// the deepest median of at least three vertices. Collision events
/// use a height-relative depth floor capped by the clay voxel; ground retains
/// its previous threshold. Undeclared collisions group by unordered source
/// region pair; declared folds retain their bone-specific measurements. Samples the regular grid at `rate` intervals per second (at least
/// `min_frames`), and the final pose of each nonlooping clip.
pub fn clipping(asset: &Asset, clips: &[Clip], rate: f64, min_frames: usize, voxel: f64) -> Value {
    clipping_with_rules(asset, clips, rate, min_frames, voxel, &Rules::empty())
}

pub(crate) fn clipping_with_rules(asset: &Asset, clips: &[Clip], rate: f64, min_frames: usize, voxel: f64, rules: &Rules) -> Value {
    clipping_with_visual(asset, clips, rate, min_frames, voxel, rules, None)
}

pub(crate) fn clipping_with_visual(asset: &Asset, clips: &[Clip], rate: f64, min_frames: usize, voxel: f64, rules: &Rules, visuals: Option<&mut PeakVisuals>) -> Value {
    clipping_impl(asset, clips, rate, min_frames, voxel, rules, visuals, false)
}

pub(crate) fn clipping_declared_and_ground(asset: &Asset, clips: &[Clip], rate: f64, min_frames: usize, voxel: f64, rules: &Rules) -> Value {
    clipping_declared_and_ground_with_visual(asset, clips, rate, min_frames, voxel, rules, None)
}

pub(crate) fn clipping_declared_and_ground_with_visual(asset: &Asset, clips: &[Clip], rate: f64, min_frames: usize, voxel:f64, rules:&Rules, visuals:Option<&mut PeakVisuals>) -> Value {
    clipping_impl(asset,clips,rate,min_frames,voxel,rules,visuals,true)
}

fn clipping_impl(asset: &Asset, clips: &[Clip], rate: f64, min_frames: usize, voxel: f64, rules: &Rules, mut visuals: Option<&mut PeakVisuals>, declared_only: bool) -> Value {
    let capture = visuals.is_some();
    let owner = dominant_bone(asset);
    let nb = asset.bones.len();
    let name = |b: usize| asset.bones[b].name.clone();
    let (lo, hi) = gb_rig::asset::bounds_of(&asset.positions);
    let height = (hi[1] - lo[1]).max(1e-9);
    let ground = lo[1];
    // A coarse clay voxel is not a visibility bound (particularly for kept
    // meshes or locally refined clay). Retain robust median + three-ray
    // confirmation, but allow clipping from one percent of the height.
    let collision_floor = voxel.min(0.01 * height);
    let mut area = vec![0.0; asset.vertex_count()];
    for t in asset.indices.chunks_exact(3) {
        let [a,b,c] = [t[0],t[1],t[2]].map(|i| vtx(&asset.positions,i as usize));
        let third = len(cross(sub(b,a),sub(c,a))) / 6.0;
        for &v in t { area[v as usize] += third; }
    }
    let region = |v: usize| asset.region[v] as usize;
    let mut region_area = vec![0.0; asset.regions.len()];
    for (v,a) in area.iter().enumerate() { region_area[region(v)] += a; }
    let sk = Skeleton::new(asset);
    let tree_dist = |a: usize, b: usize| sk.dist(a, b);
    let path_heads = |a: usize, b: usize| sk.path_heads(a, b);
    // Bone regions that share a mesh edge at rest are one skin.
    let mut joined = std::collections::HashSet::new();
    let mut region_joined = std::collections::HashSet::new();
    let mut bone_area = vec![0.0;nb];
    for (v,a) in area.iter().enumerate() { bone_area[owner[v]] += a; }
    for (a, b) in edges(&asset.indices) {
        let (x, y) = (owner[a as usize], owner[b as usize]);
        if x != y { joined.insert((x.min(y), x.max(y))); }
        let (x,y) = (region(a as usize),region(b as usize));
        if x != y { region_joined.insert((x.min(y),x.max(y))); }
    }
    // A fold sits at the joint the two parts share: a buried vertex within
    // `reach` of a joint on a short path between its bone and the one it entered.
    let reach = 0.08 * height;
    let kind = |a: usize, b: usize, v: usize| -> &'static str {
        if a == b { return "joint"; }
        let p = vtx(&asset.positions, v);
        if tree_dist(a, b) <= 3 && path_heads(a, b).iter().any(|h| len(sub(p, *h)) <= reach) { return "joint"; }
        if joined.contains(&(a.min(b), a.max(b))) { "fused" } else { "collision" }
    };
    // Parts that stand on the floor at rest (feet, hooves, a belly) may touch it.
    let tol = 0.01 * height;
    let mut contact = vec![false; nb];
    for v in 0..asset.vertex_count() { if (asset.positions[3 * v + 1] as f64) < ground + 2.0 * tol { contact[owner[v]] = true; } }
    let rest_inside = if !declared_only || clips.iter().any(|c| rules.has_fold(&c.name)) {
        inside_set(&Bvh::new(&asset.positions, &asset.indices), &asset.positions, &asset.normals, height)
    } else { vec![] };

    let mut out = BTreeMap::new();
    for c in clips {
        let frames = min_frames.max((c.duration * rate).ceil() as usize);
        // kind -> (max vertices in one frame, time of it, deepest)
        let mut summary: BTreeMap<&str, (usize, f64, f64)> = BTreeMap::new();
        let mut events: BTreeMap<(&str, usize, usize, Option<usize>), ClipEvent> = BTreeMap::new();
        // Each region pair has its own combined median, and stores the actual
        // bone direction at that median for inspect's isolated view.
        let mut pairs: BTreeMap<(usize,usize,Option<(usize,usize)>), (ClipEvent,usize,usize)> = BTreeMap::new();
        let mut observed=vec![];
        for (t, represents_interval) in review_moments(c, frames) {
            if declared_only && !rules.has_fold(&c.name) && !gb_core::json::on_ground(&c.report, t) { continue; }
            if capture && declared_only { observed.push(t); }
            let (pos, nrm) = posed_skin(asset, Some(c), t);
            let depths: Vec<(usize, Option<(f64, usize)>)> = if !declared_only || rules.has_fold(&c.name) {
                let bvh = Bvh::new(&pos, &asset.indices);
                let inside = inside_set(&bvh, &pos, &nrm, height);
                let fresh: Vec<usize> = (0..inside.len()).filter(|&v| inside[v] && !rest_inside[v]).collect();
                fresh.par_iter().map(|&v| (v, confirmed_hit(&bvh, &pos, &nrm, v, height))).collect()
            } else { vec![] };
            // Depths per (kind, bone, into); the median is robust to a single
            // vertex wedged between two close surfaces.
            let mut frame: BTreeMap<(&str, usize, usize), Vec<(f64, usize)>> = BTreeMap::new();
            let mut hits = HashMap::new();
            for (v, d) in &depths {
                let Some((d, hit)) = d else { continue };
                let into = owner[*hit];
                hits.insert(*v, *hit);
                frame.entry((kind(owner[*v], into, *v), owner[*v], into)).or_default().push((*d, *v));
            }
            // Swimming and flying have no floor.
            let grounded = gb_core::json::on_ground(&c.report, t);
            for v in (0..pos.len() / 3).filter(|_| grounded) {
                let below = ground - pos[3 * v + 1] as f64;
                if below > tol && !contact[owner[v]] { frame.entry(("ground", owner[v], owner[v])).or_default().push((below, v)); }
            }
            let mut per_kind: BTreeMap<&str, (usize, f64)> = BTreeMap::new();
            let mut pair_frame: BTreeMap<(usize,usize,Option<(usize,usize)>), BTreeMap<(usize,usize),Vec<(f64,usize)>>> = BTreeMap::new();
            for (&(k, a, b), ds) in frame.iter_mut() {
                ds.sort_by(|x, y| x.0.total_cmp(&y.0));
                let s = per_kind.entry(k).or_insert((0, 0.0));
                s.0 += ds.len();
                s.1 = s.1.max(ds[ds.len() / 2].0);
                if k == "collision" || k == "ground" {
                    // Never excuse a real collision. Require proof of separation at
                    // this sample before grouping a ray-exit fold by declaration.
                    let rule = if k == "collision" && ds.len() >= 3 {
                        let v = ds[ds.len() / 2].1;
                        rules.fold(&c.name, &asset.bones[a].name, vtx(&asset.positions, v), || {
                            crate::inspect::patch_separation(&pos, &asset.indices, &owner, [a, b]).is_some()
                        })
                    } else { None };
                    if declared_only && k == "collision" && rule.is_none() { continue; }
                    // A declared limit can be stricter than the ordinary voxel filter.
                    if k == "collision" && rule.is_none() {
                        for &(d,v) in ds.iter() {
                            let (x,y) = (region(v),region(hits[&v]));
                            pair_frame.entry(pair_key(x,y,a,b)).or_default().entry((a,b)).or_default().push((d,v));
                        }
                    } else {
                        let event = events.entry((k, a, b, rule)).or_default();
                        if event.observe(t, ds, if rule.is_some() { 0. } else { voxel }) && capture {
                            event.visual = Some(Box::new(PeakVisual { vertices: ds.iter().map(|&(_,v)|v).collect(),
                                target: if k == "ground" { None } else { hits.get(&event.vertex).copied() } }));
                        }
                    }
                }
            }
            for ((x,y,bones), groups) in &pair_frame {
                let mut ds: Vec<_> = groups.values().flatten().copied().collect();
                ds.sort_by(|a,b| a.0.total_cmp(&b.0));
                let rep = representative(groups,&ds,collision_floor);
                let row = pairs.entry((*x,*y,*bones)).or_default();
                let old = (row.0.median, row.0.count);
                let samples = row.0.samples;
                if row.0.observe(t,&rep,collision_floor) && capture {
                    row.0.visual = Some(Box::new(PeakVisual { vertices: rep.iter().map(|&(_,v)|v).collect(),
                        target: hits.get(&row.0.vertex).copied() }));
                }
                if row.0.samples == samples { continue; }
                if (row.0.median,row.0.count) > old {
                    row.1 = owner[row.0.vertex];
                    row.2 = owner[hits[&row.0.vertex]];
                }
                // Rest surface area, not vertex count, limits tessellation bias.
                // Only qualifying depths contribute; each source vertex occurs
                // once in a frame, and the smaller affected part counts too.
                let mut shares = [0.0_f64;2];
                let (area_x,area_y) = if let Some((a,b)) = bones {(bone_area[*a],bone_area[*b])}
                    else {(region_area[*x],region_area[*y])};
                for &(_,v) in ds.iter().filter(|(d,_)| *d >= collision_floor) {
                    let lane = if let Some((a,_)) = bones {usize::from(owner[v] != *a)} else {usize::from(region(v) != *x)};
                    shares[lane] += area[v];
                }
                let share = (shares[0]/area_x.max(1e-30)).max(shares[1]/area_y.max(1e-30));
                row.0.affected_share = row.0.affected_share.max(share);
                // A one-shot's final pose may be held by the player. It meets
                // the same area limits as persistent overlap, but adds no time.
                let broad = share >= 0.10;
                let separated = bones.is_none() && !region_joined.contains(&(*x,*y)) && share >= 0.005;
                if represents_interval {
                    row.0.broad_samples += usize::from(broad);
                    row.0.separated_samples += usize::from(separated);
                } else {
                    row.0.at_end = broad || separated;
                }
            }
            for (k, (n, d)) in per_kind {
                let s = summary.entry(k).or_insert((0, 0.0, 0.0));
                if (n, d) > (s.0, s.2) { *s = (n, t, d); }
            }
        }
        let mut entry = serde_json::Map::new();
        for k in ["joint", "fused", "collision", "ground"] {
            let (n, t, d) = summary.get(k).copied().unwrap_or((0, 0.0, 0.0));
            entry.insert(k.into(), json!({"vertices": n, "time": r(t), "medianDepth": r(d), "depthOfHeight": r(d / height)}));
        }
        // Optimize against every qualifying event.
        for k in ["collision", "ground"] {
            let depth = events.iter().filter(|((kind, _, _, _), _)| *kind == k)
                .map(|(_, p)| p.median).chain(pairs.values().filter(|_| k == "collision").map(|p| p.0.median)).fold(0.0, f64::max);
            entry[k]["maxDepthOfHeight"] = json!(depth / height);
        }
        let mut ev: Vec<Value> = events.iter().filter(|(_, p)| p.count > 0).map(|(&(k, a, b, rule), p)| {
            let mut e = json!({"kind": k, "bone": name(a), "from": p.from, "to": p.to, "peakVertices": p.count,
                "peakTime": p.time,
                "medianVertex": p.vertex, "depth": r(p.median), "depthOfHeight": r(p.median / height), "deepestVertex": r(p.deepest)});
            if let (Some(out), Some(v)) = (visuals.as_deref_mut(), p.visual.as_deref()) {
                record_peak_visual(out,(c.name.clone(), k.to_owned(), p.vertex, p.time.to_bits()),v);
            }
            if k == "collision" { e["into"] = json!(name(b)); }
            e["restAt"] = json!(vtx(&asset.positions, p.vertex));
            if let Some(i) = rule {
                e["depthInterpretation"] = json!("distantRayExit");
                rules.mark(&mut e, i, p.median * rules.meters_per_unit);
            }
            e
        }).collect();
        for ((x,y,bones),(p,a,b)) in pairs {
            if p.count == 0 { continue; }
            // Sampled time, not first-to-last span: separated bursts cannot
            // pretend to be a continuous collision.
            let seconds = p.broad_samples as f64 * c.duration / frames as f64;
            let mut e = json!({"kind":"collision","bone":name(a),"into":name(b),
                "between":[asset.regions[x],asset.regions[y]],"from":p.from,"to":p.to,
                "peakVertices":p.count,"peakTime":p.time,"medianVertex":p.vertex,
                "depth":r(p.median),"depthOfHeight":r(p.median/height),"deepestVertex":r(p.deepest),
                "restAt":vtx(&asset.positions,p.vertex),"affectedSurfaceShare":p.affected_share.min(1.0),
                "broadSampleSeconds":seconds,"broadSampleShare":p.broad_samples as f64 / frames as f64,
                "separatedSampleSeconds":p.separated_samples as f64 * c.duration / frames as f64,
                "separatedSampleShare":p.separated_samples as f64 / frames as f64});
            if let (Some(out), Some(v)) = (visuals.as_deref_mut(), p.visual.as_deref()) {
                record_peak_visual(out,(c.name.clone(), "collision".to_owned(), p.vertex, p.time.to_bits()),v);
            }
            if p.at_end { e["atEnd"] = json!(true); }
            if let Some((x,y)) = bones { e["betweenBones"] = json!([name(x),name(y)]); }
            ev.push(e);
        }
        ev.sort_by(|x,y| crate::gates::ordinary_clip_warning(y).cmp(&crate::gates::ordinary_clip_warning(x))
            .then_with(|| y["depthOfHeight"].as_f64().unwrap().total_cmp(&x["depthOfHeight"].as_f64().unwrap())));
        entry.insert("events".into(), json!(ev));
        entry.insert("frames".into(), json!(review_moments(c, frames).count()));
        entry.insert("sampleIntervals".into(), json!(frames));
        if capture && declared_only {entry.insert("denseObservedTimes".into(),json!(observed));}
        out.insert(c.name.clone(), Value::Object(entry));
    }
    json!({"clips": out, "note": "joint: folding into a part near the joint they share (expected at a bend). fused: folding into a farther part it shares skin with at rest (the rest pose fuses them: give clearance, or, for an upper limb enclosed in the body, rig its skin: describe --part chain). collision: entering a part it did not touch at rest (fix the motion). ground: a non-contact part below the rest floor. Collision events group by source-region pair (declared folds stay separate), with 3+ vertices and a median depth of at least the smaller of one voxel or 1% of height; ground retains its voxel threshold. Peak time and vertex count refer to the deepest qualifying median; affectedSurfaceShare is the largest fraction of either region's rest area at qualifying depth, broadSampleSeconds estimates time with at least 10% affected area; separatedSampleSeconds estimates time with at least 0.5% affected area on a distinct region pair with no mesh edge joining them at rest. Same-region collisions group by bone pair, and depth uses the deepest qualifying bone group when one exists."})
}

#[cfg(test)]
mod clipping_tests {
    use super::*;

    #[test]
    fn root_clearance_is_independent_of_export_scale() {
        let mut recipe = gb_core::Recipe::from_value(crate::bodies::walker("walker")).unwrap();
        recipe.0["limbs"][0]["rootReach"] = json!(0.5);
        let mut asset = gb_rig::assemble(&recipe, &Default::default()).unwrap();
        let apps = appendages(&recipe, &asset);
        let seams = |a: &Asset, scale| {
            let report = rest_fusion_scaled(a, &apps, scale);
            report["fused"].as_array().unwrap().iter().map(|f|
                (f["bone"].clone(), f["with"].clone(), f["vertices"].clone(), f["reachOfHeight"].clone())
            ).collect::<Vec<_>>()
        };
        let before = seams(&asset, 1.0);
        assert!(!before.is_empty());
        gb_game::scale_asset(&mut asset, &mut [], 4.0);
        assert_eq!(before, seams(&asset, 4.0));
    }

    #[test]
    fn deep_patch_survives_shallow_majority_and_same_region_pairs_stay_distinct() {
        let mut groups = BTreeMap::new();
        groups.insert((0,1),vec![(0.012_f64,0);100]);
        groups.insert((2,3),vec![(0.060,1);3]);
        let mut pooled: Vec<_> = groups.values().flatten().copied().collect();
        pooled.sort_by(|a,b| a.0.partial_cmp(&b.0).unwrap());
        let chosen = representative(&groups,&pooled,0.01);
        let mut event = ClipEvent::default();
        event.observe(0.25,&chosen,0.01);
        assert_eq!((event.median,event.count,event.vertex),(0.060,3,1));
        assert_eq!(pair_key(4,4,1,2),pair_key(4,4,2,1));
        assert_ne!(pair_key(4,4,1,2),pair_key(4,4,3,4));
        assert_eq!(pair_key(4,5,1,2),pair_key(5,4,3,4));
        groups.clear();
        groups.insert((0,1),vec![(0.02,0);2]);
        groups.insert((2,3),vec![(0.03,1);2]);
        assert_eq!(representative(&groups,&[(0.02,0),(0.02,0),(0.03,1),(0.03,1)],0.01).len(),4);
    }

    #[test]
    fn peak_requires_count_and_depth_at_the_same_time() {
        let mut event = ClipEvent::default();
        event.observe(0.0, &[(0.01, 1); 6], 0.02);
        event.observe(0.1, &[(0.12, 2)], 0.02);
        assert_eq!(event.count, 0);
        event.observe(0.2, &[(0.03, 3); 5], 0.02);
        event.observe(0.3, &[(0.02, 4), (0.07, 5), (0.08, 6)], 0.02);
        event.observe(0.4, &[(0.04, 7); 7], 0.02);
        assert_eq!((event.from, event.to, event.time), (0.2, 0.4, 0.3));
        assert_eq!((event.count, event.median, event.vertex, event.deepest), (3, 0.07, 5, 0.08));
    }
}
