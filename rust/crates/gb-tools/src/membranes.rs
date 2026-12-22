//! Membranes checked on the skin as built and at sampled clip poses: rails
//! crossing, faces turning over, spans collapsing, and roots pulling away
//! from their anchors (`membrane.rootGap`, beyond half a clay voxel or half
//! the sheet's thickness, whichever is larger). Distances are reported in
//! metres. The free-edge bow (how far the tip edge between the
//! rails strays from the straight chord between its corners, as a share of
//! that chord) is measured alongside, for review.
use gb_core::math::*;
use gb_motion::skinning::pose_at;
use gb_motion::Clip;
use gb_rig::Asset;
use serde_json::{json, Value};

fn r(v: f64) -> f64 { round_dp(v, 6) }

/// Linear-blend skin one dense vertex with world bone transforms.
fn skin(asset: &Asset, wm: &[[f64; 9]], wp: &[V3], v: usize) -> V3 {
    let x = [asset.positions[3 * v] as f64, asset.positions[3 * v + 1] as f64, asset.positions[3 * v + 2] as f64];
    let mut out = [0.0; 3];
    for k in 0..4 {
        let w = asset.skin_weight[4 * v + k] as f64;
        if w == 0.0 { continue; }
        let b = asset.skin_index[4 * v + k] as usize;
        out = add(out, scale(moved(asset, wm, wp, b, x), w));
    }
    out
}

/// A rest point carried by one bone.
fn moved(asset: &Asset, wm: &[[f64; 9]], wp: &[V3], b: usize, x: V3) -> V3 {
    let m = &wm[b];
    let d = sub(x, asset.bones[b].rest);
    add(wp[b], [m[0] * d[0] + m[3] * d[1] + m[6] * d[2], m[1] * d[0] + m[4] * d[1] + m[7] * d[2], m[2] * d[0] + m[5] * d[1] + m[8] * d[2]])
}

/// Sample times of a clip: its keys and `frames` even steps.
fn times(c: &Clip, frames: usize) -> Vec<f64> {
    let mut t: Vec<f64> = c.times.iter().map(|&x| x as f64).collect();
    t.extend((0..=frames).map(|i| c.duration * i as f64 / frames as f64));
    t.sort_by(f64::total_cmp);
    t.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    t
}

/// The free edge (the last column, from rail A to rail B): its largest
/// distance from the chord between its corners over the chord's length.
fn bow(columns: usize, rows: usize, closed: bool, grid: &[V3]) -> f64 {
    // A ring has no free edge.
    if closed { return 0.0; }
    let at = |r: usize| grid[r * (columns + 1) + columns];
    let (a, b) = (at(0), at(rows));
    let chord = sub(b, a);
    let l = len(chord);
    if l < 1e-9 { return 0.0; }
    let u = scale(chord, 1.0 / l);
    (0..=rows).map(|r| { let d = sub(at(r), a); len(sub(d, scale(u, dot(d, u)))) }).fold(0.0, f64::max) / l
}

/// Distance from `p` to row `row` of the grid, as a polyline.
fn rail_distance(grid: &[V3], columns: usize, row: usize, p: V3) -> f64 {
    let at = |c: usize| grid[row * (columns + 1) + c];
    (0..columns).map(|c| {
        let (a, b) = (at(c), at(c + 1));
        let ab = sub(b, a);
        let l2 = dot(ab, ab);
        let t = if l2 > 0.0 { (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
        len(sub(p, add(a, scale(ab, t))))
    }).fold(f64::INFINITY, f64::min)
}

/// How far a membrane root may sit from its anchor, in recipe units: half a
/// clay voxel, or half the sheet's thickness if that is larger. Within it
/// the anchor stays inside the sheet's clay neighbourhood; beyond it the
/// sheet has pulled away even if it is intact.
pub fn root_tolerance(voxel: f64, thickness: f64) -> f64 { (0.5 * voxel).max(0.5 * thickness) }

/// Every membrane's faults at rest and at sampled poses of every clip.
/// `voxel` is the clay voxel in recipe units; `s` converts recipe units to
/// metres for the report.
pub fn report(asset: &Asset, clips: &[Clip], voxel: f64, s: f64) -> Value {
    let lay = &asset.layout;
    if lay.membranes.is_empty() || asset.mesh_start.len() != lay.meshes.len() { return json!([]); }
    let mut out = vec![];
    for m in &lay.membranes {
        let start = asset.mesh_start[m.mesh];
        let n = (m.columns + 1) * (m.rows + 1);
        let anchors: Vec<_> = m.rails.iter().flatten().collect();
        // Rest anchor points in the asset's grounded space.
        let rest_anchor: Vec<V3> = anchors.iter().map(|a| add(a.point, [0.0, asset.ground, 0.0])).collect();
        let bone: Vec<Option<usize>> = anchors.iter().map(|a| asset.bone_index.get(&a.bone).copied()).collect();
        let tolerance = root_tolerance(voxel, m.thickness);
        // Faults, the largest root gap with the anchor it belongs to, and the bow.
        let sample = |clip: Option<&Clip>, t: f64| -> (Vec<gb_parts::membrane::Fault>, (f64, usize), f64) {
            let (wm, wp) = pose_at(asset, clip, t);
            let grid: Vec<V3> = (0..n).map(|k| scale(add(skin(asset, &wm, &wp, start + k), skin(asset, &wm, &wp, start + n + k)), 0.5)).collect();
            let faults = gb_parts::membrane::check(m.columns, m.rows, m.closed, &grid, 2.0 * m.thickness);
            // The gap from each anchor, moved with its bone, to its rail as
            // exported (the grid's first or last row), so the column spacing
            // does not count as a gap.
            let gap = m.roots.iter().zip(&rest_anchor).zip(&bone).enumerate()
                .filter_map(|(i, ((&k, &p), b))| b.map(|b| (rail_distance(&grid, m.columns, k / (m.columns + 1), moved(asset, &wm, &wp, b, p)), i)))
                .fold((0.0, 0), |a, x| if x.0 > a.0 { x } else { a });
            (faults, gap, bow(m.columns, m.rows, m.closed, &grid))
        };
        let gap_fault = |gap: (f64, usize), clip: Option<&str>, t: Option<f64>| -> Option<Value> {
            if gap.0 <= tolerance { return None; }
            let mut v = json!({"code": "membrane.rootGap", "anchor": anchors[gap.1].path, "value": r(gap.0 * s), "allowed": r(tolerance * s)});
            if let Some(c) = clip { v["clip"] = json!(c); }
            if let Some(t) = t { v["time"] = json!(r(t)); }
            Some(v)
        };
        let (rest_faults, rest_gap_at, rest_bow) = sample(None, 0.0);
        let rest_gap = rest_gap_at.0;
        let mut rest_fault_json: Vec<Value> = vec![];
        let fault_json = |f: &gb_parts::membrane::Fault, t: Option<f64>| {
            let mut v = json!({"code": f.code, "column": f.column, "value": r(f.value)});
            if let Some(row) = f.row { v["row"] = json!(row); }
            if let Some(t) = t { v["time"] = json!(r(t)); }
            v
        };
        rest_fault_json.extend(rest_faults.iter().map(|f| fault_json(f, None)));
        rest_fault_json.extend(gap_fault(rest_gap_at, None, None));
        let mut per_clip = serde_json::Map::new();
        let mut total = rest_fault_json.len();
        let mut worst_gap = rest_gap;
        let mut worst_bow = rest_bow;
        for c in clips {
            let mut faults = vec![];
            let mut gap = (0.0f64, 0usize, 0.0f64);
            let mut bent: f64 = 0.0;
            let ts = times(c, 16);
            let mut open = false;
            for &t in &ts {
                let (f, g, b) = sample(Some(c), t);
                open |= f.is_empty();
                if g.0 > gap.0 { gap = (g.0, g.1, t); }
                bent = bent.max(b);
                // The first sample of each fault code and column is enough to find it.
                for x in f {
                    if !faults.iter().any(|(y, _): &(gb_parts::membrane::Fault, f64)| y.code == x.code && y.column == x.column) { faults.push((x, t)); }
                }
            }
            // A sheet declared to fold may close, cross and turn over. What it
            // does is still listed, so that a mangled one can be told from a folded one.
            let folded = if m.folds { std::mem::take(&mut faults) } else { vec![] };
            let mut listed: Vec<Value> = faults.iter().map(|(f, t)| fault_json(f, Some(*t))).collect();
            listed.extend(gap_fault((gap.0, gap.1), Some(&c.name), Some(gap.2)));
            total += listed.len();
            worst_gap = worst_gap.max(gap.0);
            worst_bow = worst_bow.max(bent);
            let mut row = json!({"samples": ts.len(), "maxRootGap": r(gap.0 * s), "maxBow": r(bent), "faults": listed});
            if let Some(t) = folded.iter().map(|f| f.1).min_by(f64::total_cmp) {
                row["closesAt"] = json!(r(t));
                row["folded"] = folded.iter().map(|(f, t)| fault_json(f, Some(*t))).collect();
                if !open { row["neverOpen"] = json!(true); }
            }
            per_clip.insert(c.name.clone(), row);
        }
        out.push(json!({
            "name": m.name, "uid": m.uid, "path": format!("/parts/{}", m.source),
            "grid": [m.columns, m.rows], "thickness": m.thickness,
            "anchors": anchors.iter().map(|a| json!({"path": a.path, "kind": a.kind, "target": a.target, "bone": a.bone})).collect::<Vec<_>>(),
            "rest": {"maxRootGap": r(rest_gap * s), "bow": r(rest_bow), "faults": rest_fault_json},
            "clips": per_clip, "faults": total, "maxRootGap": r(worst_gap * s), "rootGapTolerance": r(tolerance * s), "maxBow": r(worst_bow),
            "pass": total == 0,
        }));
    }
    Value::Array(out)
}
