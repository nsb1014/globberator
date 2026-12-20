//! Membranes checked on the skin as built and at sampled clip poses: rails
//! crossing, faces turning over, spans collapsing, and roots pulling away
//! from their anchors. The free-edge bow (how far the tip edge between the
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
fn bow(columns: usize, rows: usize, grid: &[V3]) -> f64 {
    let at = |r: usize| grid[r * (columns + 1) + columns];
    let (a, b) = (at(0), at(rows));
    let chord = sub(b, a);
    let l = len(chord);
    if l < 1e-9 { return 0.0; }
    let u = scale(chord, 1.0 / l);
    (0..=rows).map(|r| { let d = sub(at(r), a); len(sub(d, scale(u, dot(d, u)))) }).fold(0.0, f64::max) / l
}

/// Every membrane's faults at rest and at sampled poses of every clip.
pub fn report(asset: &Asset, clips: &[Clip]) -> Value {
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
        let sample = |clip: Option<&Clip>, t: f64| -> (Vec<gb_parts::membrane::Fault>, f64, f64) {
            let (wm, wp) = pose_at(asset, clip, t);
            let grid: Vec<V3> = (0..n).map(|k| scale(add(skin(asset, &wm, &wp, start + k), skin(asset, &wm, &wp, start + n + k)), 0.5)).collect();
            let faults = gb_parts::membrane::check(m.columns, m.rows, &grid, 2.0 * m.thickness);
            let gap = m.roots.iter().zip(&rest_anchor).zip(&bone).filter_map(|((&k, &p), b)| b.map(|b| len(sub(grid[k], moved(asset, &wm, &wp, b, p))))).fold(0.0, f64::max);
            (faults, gap, bow(m.columns, m.rows, &grid))
        };
        let (rest_faults, rest_gap, rest_bow) = sample(None, 0.0);
        let fault_json = |f: &gb_parts::membrane::Fault, t: Option<f64>| {
            let mut v = json!({"code": f.code, "column": f.column, "value": r(f.value)});
            if let Some(row) = f.row { v["row"] = json!(row); }
            if let Some(t) = t { v["time"] = json!(r(t)); }
            v
        };
        let mut per_clip = serde_json::Map::new();
        let mut total = rest_faults.len();
        let mut worst_gap = rest_gap;
        let mut worst_bow = rest_bow;
        for c in clips {
            let mut faults = vec![];
            let mut gap: f64 = 0.0;
            let mut bent: f64 = 0.0;
            let ts = times(c, 16);
            for &t in &ts {
                let (f, g, b) = sample(Some(c), t);
                gap = gap.max(g);
                bent = bent.max(b);
                // The first sample of each fault code and column is enough to find it.
                for x in f {
                    if !faults.iter().any(|(y, _): &(gb_parts::membrane::Fault, f64)| y.code == x.code && y.column == x.column) { faults.push((x, t)); }
                }
            }
            total += faults.len();
            worst_gap = worst_gap.max(gap);
            worst_bow = worst_bow.max(bent);
            per_clip.insert(c.name.clone(), json!({"samples": ts.len(), "maxRootGap": r(gap), "maxBow": r(bent),
                "faults": faults.iter().map(|(f, t)| fault_json(f, Some(*t))).collect::<Vec<_>>()}));
        }
        out.push(json!({
            "name": m.name, "uid": m.uid, "path": format!("/parts/{}", m.source),
            "grid": [m.columns, m.rows], "thickness": m.thickness,
            "anchors": anchors.iter().map(|a| json!({"path": a.path, "kind": a.kind, "target": a.target, "bone": a.bone})).collect::<Vec<_>>(),
            "rest": {"maxRootGap": r(rest_gap), "bow": r(rest_bow), "faults": rest_faults.iter().map(|f| fault_json(f, None)).collect::<Vec<_>>()},
            "clips": per_clip, "faults": total, "maxRootGap": r(worst_gap), "maxBow": r(worst_bow),
            "pass": total == 0,
        }));
    }
    Value::Array(out)
}
