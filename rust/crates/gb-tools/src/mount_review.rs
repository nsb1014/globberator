//! Phase 8 pilot: where a mounted part sits in its host, in a cutaway.
//!
//! `mount review` reads the assembled clay's `_REGION` tags. For each part it
//! reports seating and tip direction as separate groups: how much of the
//! part's surface is inside the host's shell (and how deep), and which way
//! its tip points against the host's surface normal at the seat. It draws a
//! cross-section through the seat. A part fused into the host's clay
//! (`surface: joined`, the default) has no separate shell to cut, and the
//! report says so instead of inventing a seat.
use anyhow::{anyhow, bail, ensure, Result};
use gb_core::math::*;
use gb_render::Image;
use gb_rig::Asset;
use serde_json::{json, Value};
use std::path::Path;

type Tri = [V3; 3];

fn tri_area(t: &Tri) -> f64 { 0.5 * len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) }

/// Möller–Trumbore: the ray's parameter at the triangle, if it hits ahead.
fn ray_hit(o: V3, d: V3, t: &Tri) -> Option<f64> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-14 { return None; }
    let inv = 1.0 / det;
    let s = sub(o, t[0]);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) { return None; }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 { return None; }
    let dist = dot(e2, q) * inv;
    (dist > 1e-12).then_some(dist)
}

/// Inside a closed shell by parity along a fixed oblique ray.
fn inside(p: V3, shell: &[Tri]) -> bool {
    #[expect(clippy::approx_constant, reason = "asymmetric ray components avoid axis/edge symmetry; not Euler gamma")]
    const D: V3 = [0.5773, 0.5774, 0.5772];
    shell.iter().filter(|t| ray_hit(p, D, t).is_some()).count() % 2 == 1
}

/// Distance from `p` to the closest point of triangle `t`.
fn point_tri(p: V3, t: &Tri) -> f64 {
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    let q = if d1 <= 0.0 && d2 <= 0.0 { a } else {
        let bp = sub(p, b);
        let (d3, d4) = (dot(ab, bp), dot(ac, bp));
        if d3 >= 0.0 && d4 <= d3 { b } else {
            let vc = d1 * d4 - d3 * d2;
            if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { add(a, scale(ab, d1 / (d1 - d3))) } else {
                let cp = sub(p, c);
                let (d5, d6) = (dot(ab, cp), dot(ac, cp));
                if d6 >= 0.0 && d5 <= d6 { c } else {
                    let vb = d5 * d2 - d1 * d6;
                    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { add(a, scale(ac, d2 / (d2 - d6))) } else {
                        let va = d3 * d6 - d5 * d4;
                        if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
                            add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))))
                        } else {
                            let denom = 1.0 / (va + vb + vc);
                            add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
                        }
                    }
                }
            }
        }
    };
    len(sub(p, q))
}

// Keep world Y vertical in side/elevation sections, and Z vertical in top views.
fn section_axes(axis: usize) -> (usize, usize) {
    [(2, 1), (0, 2), (0, 1)][axis]
}

/// Segment of triangle `t` cut by the plane `x[axis] = value`, in the other two axes.
fn cut(t: &Tri, axis: usize, value: f64) -> Option<([f64; 2], [f64; 2])> {
    let (u, v) = section_axes(axis);
    let mut pts = vec![];
    for k in 0..3 {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        let (da, db) = (a[axis] - value, b[axis] - value);
        if (da < 0.0) != (db < 0.0) {
            let s = da / (da - db);
            pts.push([a[u] + s * (b[u] - a[u]), a[v] + s * (b[v] - a[v])]);
        }
    }
    (pts.len() == 2).then(|| (pts[0], pts[1]))
}

fn line(img: &mut Image, a: (f64, f64), b: (f64, f64), c: [u8; 3], width: i32) {
    let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs())).ceil().max(1.0) as usize;
    for i in 0..=n {
        let s = i as f64 / n as f64;
        let (x, y) = (a.0 + s * (b.0 - a.0), a.1 + s * (b.1 - a.1));
        for dx in 0..width { for dy in 0..width { if x >= 0.0 && y >= 0.0 { img.set(x as usize + dx as usize, y as usize + dy as usize, c); } } }
    }
}

fn find_regions(asset: &Asset, names: &[String]) -> Vec<u32> {
    names.iter().filter_map(|n| asset.regions.iter().position(|r| r == n)).map(|i| i as u32).collect()
}

/// Resolve a requested UID into reviewable region groups. Mirrored pairs (`_L`
/// and `_R`) are evaluated separately so each side keeps its own seat, tip
/// direction, host normal and cutaway plane instead of averaging onto the midplane.
fn region_groups(asset: &Asset, uid: &str) -> Vec<(String, Vec<u32>)> {
    let left = find_regions(asset, &[format!("{uid}_L"), format!("{uid}_tip_L")]);
    let right = find_regions(asset, &[format!("{uid}_R"), format!("{uid}_tip_R")]);
    if !left.is_empty() && !right.is_empty() {
        return vec![(format!("{uid}_L"), left), (format!("{uid}_R"), right)];
    }
    let all = find_regions(asset, &[uid.to_owned(), format!("{uid}_L"), format!("{uid}_R"), format!("{uid}_tip"), format!("{uid}_tip_L"), format!("{uid}_tip_R")]);
    if all.is_empty() { vec![] } else { vec![(uid.to_owned(), all)] }
}

/// Parse `x=0.1`, `y=0.5` or `z=-0.2`.
pub fn parse_plane(s: &str) -> Result<(usize, f64)> {
    let (a, v) = s.split_once('=').ok_or_else(|| anyhow!("--plane AXIS=VALUE, e.g. x=0"))?;
    let axis = match a { "x" => 0, "y" => 1, "z" => 2, _ => bail!("--plane axis is x, y or z") };
    Ok((axis, v.parse()?))
}

pub fn review(asset: &Asset, uids: &[String], plane: Option<(usize, f64)>, out: &Path) -> Result<Value> {
    ensure!(!asset.positions.is_empty(), "nothing is meshed to review");
    gb_core::file_access::create_dir_all(out)?;
    let p = |v: u32| { let v = v as usize; [asset.positions[3 * v] as f64, asset.positions[3 * v + 1] as f64, asset.positions[3 * v + 2] as f64] };
    let nrm = |v: usize| [asset.normals[3 * v] as f64, asset.normals[3 * v + 1] as f64, asset.normals[3 * v + 2] as f64];
    let mut groups: Vec<(String, Vec<u32>)> = vec![];
    for uid in uids {
        let g = region_groups(asset, uid);
        ensure!(!g.is_empty(), "no part {uid:?} in the clay's regions {:?}", asset.regions);
        groups.extend(g);
    }
    let all_part_regions: Vec<u32> = groups.iter().flat_map(|(_, ids)| ids.iter().copied()).collect();
    let mut parts = vec![];
    let mut sections: Vec<(String, Vec<Tri>, bool)> = vec![];
    // Host: every triangle none of the named parts own.
    let tris: Vec<([u32; 3], [u32; 3])> = asset.indices.chunks_exact(3).map(|t| ([t[0], t[1], t[2]], [asset.region[t[0] as usize], asset.region[t[1] as usize], asset.region[t[2] as usize]])).collect();
    let host: Vec<Tri> = tris.iter().filter(|(_, r)| !r.iter().any(|x| all_part_regions.contains(x))).map(|(t, _)| [p(t[0]), p(t[1]), p(t[2])]).collect();
    ensure!(!host.is_empty(), "no host surface left once {uids:?} are taken out");
    for (uid, ids) in &groups {
        let mine: Vec<([u32; 3], Tri)> = tris.iter().filter(|(_, r)| r.iter().all(|x| ids.contains(x))).map(|(t, _)| (*t, [p(t[0]), p(t[1]), p(t[2])])).collect();
        // Mixed triangles join the part to what it sits on: a fused seam.
        let seam = tris.iter().filter(|(_, r)| r.iter().any(|x| ids.contains(x)) && !r.iter().all(|x| ids.contains(x))).count();
        ensure!(!mine.is_empty(), "{uid}: no triangle of its own");
        let area: f64 = mine.iter().map(|(_, t)| tri_area(t)).sum();
        ensure!(area.is_finite() && area > 0.0, "{uid}: part has no finite positive surface area");
        let fused = seam > 0;
        // Seating: only a separate shell has an inside to measure.
        let (mut in_area, mut depth, mut seated_vertices) = (0.0, 0.0f64, vec![]);
        let verts: Vec<u32> = { let mut v: Vec<u32> = mine.iter().flat_map(|(t, _)| t.iter().copied()).collect(); v.sort_unstable(); v.dedup(); v };
        if !fused {
            for (_, t) in &mine {
                let c = scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
                if inside(c, &host) { in_area += tri_area(t); }
            }
            for &v in &verts {
                if inside(p(v), &host) {
                    seated_vertices.push(v);
                    depth = depth.max(host.iter().map(|t| point_tri(p(v), t)).fold(f64::INFINITY, f64::min));
                }
            }
        }
        // Tip direction: from the seat to the farthest exposed vertex.
        let root = if !seated_vertices.is_empty() {
            let n = seated_vertices.len() as f64;
            seated_vertices.iter().fold([0.0; 3], |a, &v| add(a, scale(p(v), 1.0 / n)))
        } else {
            // Fused: the vertices that join the host (mixed triangles) are the seat.
            let join: Vec<u32> = tris.iter().filter(|(_, r)| r.iter().any(|x| ids.contains(x)) && !r.iter().all(|x| ids.contains(x)))
                .flat_map(|(t, r)| t.iter().zip(r).filter(|(_, x)| ids.contains(x)).map(|(v, _)| *v)).collect();
            let join = if join.is_empty() { verts.clone() } else { join };
            let n = join.len() as f64;
            join.iter().fold([0.0; 3], |a, &v| add(a, scale(p(v), 1.0 / n)))
        };
        let tip = verts.iter().filter(|v| seated_vertices.binary_search(v).is_err()).map(|&v| p(v))
            .max_by(|a, b| len(sub(*a, root)).total_cmp(&len(sub(*b, root))));
        let seat = root.map(|x| round_dp(x, 4));
        let tip = if let Some(tip) = tip {
            let axis = norm(sub(tip, root));
            // The host's outward normal where the part leaves it: the nearest host vertex.
            let host_vertex = (0..asset.vertex_count()).filter(|&v| !all_part_regions.contains(&asset.region[v]))
                .min_by(|&a, &b| len(sub(p(a as u32), root)).total_cmp(&len(sub(p(b as u32), root)))).unwrap();
            let n = norm(nrm(host_vertex));
            let cosine = dot(axis, n).clamp(-1.0, 1.0);
            json!({"seat": seat, "point": tip.map(|x| round_dp(x, 4)), "length": round_dp(len(sub(tip, root)), 5), "direction": axis.map(|x| round_dp(x, 4)),
                "hostNormal": n.map(|x| round_dp(x, 4)), "angleFromNormalDeg": round_dp(cosine.acos().to_degrees(), 2),
                "elevationDeg": round_dp(axis[1].asin().to_degrees(), 2), "splayFromMidplaneDeg": round_dp(axis[0].atan2(axis[2]).to_degrees(), 2)})
        } else {
            json!({"seat": seat, "point": null, "direction": null, "reason": "the part is fully buried; there is no exposed tip"})
        };
        parts.push(json!({"uid": uid, "regions": ids.iter().map(|&i| asset.regions[i as usize].clone()).collect::<Vec<_>>(),
            "triangles": mine.len(), "area": round_dp(area, 6),
            "seating": if fused { json!({"separateShell": false, "reason": "the part is fused into the host's clay (surface joined or continuous); there is no separate inside to cut, only the seam",
                    "seamTriangles": seam}) }
                else { json!({"separateShell": true, "seatedAreaFraction": round_dp(in_area / area, 4), "exposedAreaFraction": round_dp(1.0 - in_area / area, 4),
                    "seatedArea": round_dp(in_area, 6), "exposedArea": round_dp(area - in_area, 6), "depth": round_dp(depth, 5), "seatedVertices": seated_vertices.len(), "vertices": verts.len(),
                    "depthIs": "the deepest seated vertex's distance to the host surface, in clay units"}) },
            "tip": tip}));
        sections.push((uid.clone(), mine.into_iter().map(|(_, t)| t).collect(), fused));
    }
    // The section: through the first part's seat unless a plane is given.
    let first = &parts[0]["tip"]["seat"];
    let (axis, value) = plane.unwrap_or((0, first[0].as_f64().unwrap_or(0.0)));
    let (u, v) = section_axes(axis);
    let host_segs: Vec<_> = host.iter().filter_map(|t| cut(t, axis, value)).collect();
    let part_segs: Vec<(String, bool, Vec<_>)> = sections.iter().map(|(n, ts, f)| (n.clone(), *f, ts.iter().filter_map(|t| cut(t, axis, value).map(|s| (s, scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0)))).collect())).collect();
    let all: Vec<[f64; 2]> = host_segs.iter().flat_map(|s| [s.0, s.1]).chain(part_segs.iter().flat_map(|(_, _, v)| v.iter().flat_map(|(s, _)| [s.0, s.1]))).collect();
    ensure!(!all.is_empty(), "the plane {}={value} cuts nothing; pass --plane through the part", ["x", "y", "z"][axis]);
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for q in &all { for k in 0..2 { lo[k] = lo[k].min(q[k]); hi[k] = hi[k].max(q[k]); } }
    // Frame on the parts, so the seat fills the picture, but keep the host's local outline.
    let seat_pts: Vec<[f64; 2]> = part_segs.iter().flat_map(|(_, _, v)| v.iter().flat_map(|(s, _)| [s.0, s.1])).collect();
    let (mut plo, mut phi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for q in &seat_pts { for k in 0..2 { plo[k] = plo[k].min(q[k]); phi[k] = phi[k].max(q[k]); } }
    if seat_pts.is_empty() { plo = lo; phi = hi; }
    let pad = 0.6 * (phi[0] - plo[0]).max(phi[1] - plo[1]).max(1e-6);
    let (flo, fhi) = ([plo[0] - pad, plo[1] - pad], [phi[0] + pad, phi[1] + pad]);
    let (w, h) = (900usize, 700usize);
    let sc = ((w as f64 - 40.0) / (fhi[0] - flo[0])).min((h as f64 - 80.0) / (fhi[1] - flo[1]));
    // Screen up is the section's second axis (world up when the cut is x or z, and z when the cut is y).
    let map = |q: [f64; 2]| (20.0 + (q[0] - flo[0]) * sc, h as f64 - 40.0 - (q[1] - flo[1]) * sc);
    let mut img = Image::new(w, h, [247, 247, 244]);
    for (a, b) in &host_segs { line(&mut img, map(*a), map(*b), [120, 120, 126], 2); }
    let cut_pos = [value; 1];
    let _ = cut_pos;
    let mut drawn = vec![];
    for (name, fused, segs) in &part_segs {
        let (mut inside_len, mut outside_len) = (0.0, 0.0);
        for (s, centroid) in segs {
            let l = ((s.1[0] - s.0[0]).powi(2) + (s.1[1] - s.0[1]).powi(2)).sqrt();
            let in_host = !fused && inside(*centroid, &host);
            if in_host { inside_len += l; } else { outside_len += l; }
            line(&mut img, map(s.0), map(s.1), if in_host { [40, 90, 200] } else { [225, 120, 30] }, 3);
        }
        drawn.push(json!({"uid": name, "insideHostLength": round_dp(inside_len, 5), "exposedLength": round_dp(outside_len, 5)}));
    }
    img.fill(20, 12, 14, 14, [120, 120, 126]); img.text(40, 12, "host shell", 2, [60, 60, 60]);
    img.fill(200, 12, 14, 14, [40, 90, 200]); img.text(220, 12, "part inside host (seated)", 2, [60, 60, 60]);
    img.fill(520, 12, 14, 14, [225, 120, 30]); img.text(540, 12, "part outside (exposed)", 2, [60, 60, 60]);
    img.text(20, h - 24, &format!("section {}={:.4}  axes {} right, {} up", ["x", "y", "z"][axis], value, ["x", "y", "z"][u], ["x", "y", "z"][v]), 2, [60, 60, 60]);
    let name = format!("section_{}{:+.3}.png", ["x", "y", "z"][axis], value);
    img.save(&out.join(&name))?;
    Ok(json!({"parts": parts, "section": {"plane": format!("{}={}", ["x", "y", "z"][axis], round_dp(value, 5)), "axes": {"right": (["x", "y", "z"][u]), "up": (["x", "y", "z"][v])}, "image": out.join(&name).display().to_string(), "parts": drawn,
        "note": "blue where the part's cut outline lies inside the host's shell, orange where it is exposed; a fused part has no inside and is drawn exposed"},
        "units": "clay units of the assembled recipe"}))
}
