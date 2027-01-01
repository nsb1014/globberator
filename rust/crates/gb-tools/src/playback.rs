//! Ground support sheets and playback use the actual exported skin.
use crate::render::{render_video, Source};
use anyhow::{ensure, Result};
use gb_core::{math::*, Recipe};
use gb_core::math::round_dp;
use gb_render::{camera_for, contact_sheet, render, Image, Options};
use serde_json::{json, Value};
use std::path::Path;

fn planted(events: &[Value], foot: &str, phase: f64) -> bool {
    events
        .iter()
        .filter(|e| e["foot"] == foot && (e["type"] == "footdown" || e["type"] == "footup"))
        .filter_map(|e| {
            Some((
                (phase - e["phase"].as_f64()?).rem_euclid(1.),
                e["type"] == "footdown",
            ))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .is_some_and(|(_, down)| down)
}
/// Body transfer on one timeline: front and side views with the pelvis and
/// chest paths, the support intervals and the paths' lateral, vertical and
/// forward offsets, all sampled from the exported clip. Paths are drawn around
/// their mean with drift (root travel) removed; the views magnify them.
#[allow(clippy::too_many_arguments)]
fn body_transfer(
    glb: &gb_render::GlbAsset,
    recipe: &Recipe,
    name: &str,
    d: f64,
    events: &[Value],
    feet: &[&str],
    lo: V3,
    hi: V3,
    file: &Path,
) -> Result<Value> {
    const N: usize = 96;
    const MAG: f64 = 5.;
    let joints = glb.joint_positions(None, 0.)?;
    let has = |n: &str| joints.iter().any(|j| j.0 == n);
    let spine: Vec<String> = gb_core::json::arr(recipe.get("rig"), "spine").iter().filter_map(|b| b["name"].as_str().map(String::from)).filter(|n| has(n)).collect();
    let pelvis = spine.first().cloned().unwrap_or_else(|| "pelvis".into());
    let chest = if has("chest") { "chest".to_owned() } else { spine.last().cloned().unwrap_or_else(|| pelvis.clone()) };
    let track = |bone: &str| -> Result<Vec<V3>> {
        let raw: Vec<V3> = (0..=N)
            .map(|k| glb.joint_positions(Some(name), k as f64 * d / N as f64).map(|j| j.iter().find(|x| x.0 == bone).map(|x| x.1).unwrap_or([0.; 3])))
            .collect::<Result<_>>()?;
        // Remove the drift between the first and last sample, then centre.
        let drift = sub(raw[N], raw[0]);
        let flat: Vec<V3> = raw.iter().enumerate().map(|(k, &p)| sub(p, scale(drift, k as f64 / N as f64))).collect();
        let mean = scale(flat.iter().fold([0.; 3], |a, &p| add(a, p)), 1. / flat.len() as f64);
        Ok(flat.iter().map(|&p| sub(p, mean)).collect())
    };
    let paths = [(pelvis.clone(), track(&pelvis)?, [235u8, 140, 30]), (chest.clone(), track(&chest)?, [40, 90, 220])];
    let rest_at = |bone: &str| joints.iter().find(|j| j.0 == bone).map(|j| j.1).unwrap_or([0.; 3]);
    let opts = Options { width: 480, height: 320, ground: true, ..Default::default() };
    let h=feet.len().checked_mul(20).and_then(|n|n.checked_add(650)).ok_or_else(||anyhow::anyhow!("body transfer picture: {} feet exceeds addressable height; reduce the review",feet.len()))?;
    gb_render::picture_size::picture(960,h,"body transfer picture")?;
    let mut sheet = Image::new(960,h,[247,248,248]);
    let scene = glb.scene(0, Some(name), 0., false)?;
    for (col, view) in ["front", "side"].iter().enumerate() {
        let cam = camera_for(view, lo, hi, None, None, 1.5);
        let mut img = render(&scene.meshes, &cam, &opts);
        for (bone, path, c) in &paths {
            let at = rest_at(bone);
            let pts: Vec<V3> = path.iter().map(|&p| add(at, scale(p, MAG))).collect();
            crate::motion_diagnose::polyline(&mut img, &cam, &pts, *c);
        }
        img.text(6, 6, &format!("{view}   paths x{MAG}   orange {pelvis}   blue {chest}"), 1, [20, 20, 20]);
        sheet.blit(&img, 480 * col, 0);
    }
    // Timeline: x is the cycle, shared by every row.
    let (x0, w) = (140usize, 800usize);
    let mut y = 330;
    sheet.text(8, y, "SUPPORT", 1, [30, 50, 55]);
    y += 14;
    for foot in feet {
        sheet.text(8, y, foot, 1, [30, 50, 55]);
        for k in 0..w {
            if planted(events, foot, k as f64 / w as f64) {
                sheet.fill(x0 + k, y, 1, 12, [25, 139, 130]);
            }
        }
        y += 20;
    }
    let mut ranges = serde_json::Map::new();
    for (axis, label) in [(0usize, "lateral x"), (1, "vertical y"), (2, "forward z")] {
        let top = y + 6;
        let h = 70usize;
        let m = paths.iter().flat_map(|(_, p, _)| p.iter().map(|q| q[axis].abs())).fold(1e-6, f64::max);
        sheet.text(8, top, label, 1, [30, 50, 55]);
        sheet.text(8, top + 14, &format!("+-{:.1} mm", m * 1000.), 1, [30, 50, 55]);
        sheet.fill(x0, top + h / 2, w, 1, [200, 200, 200]);
        for (_, path, c) in &paths {
            let pts: Vec<(i64, i64)> = path.iter().enumerate()
                .map(|(k, p)| ((x0 + k * w / N) as i64, (top as f64 + h as f64 / 2. - p[axis] / m * (h as f64 / 2. - 2.)) as i64))
                .collect();
            for seg in pts.windows(2) {
                crate::motion_diagnose::line(&mut sheet, seg[0], seg[1], *c);
            }
        }
        for (bone, path, _) in &paths {
            let (a, b) = path.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[axis]), b.max(p[axis])));
            ranges.entry(bone.clone()).or_insert_with(|| json!({})).as_object_mut().unwrap()
                .insert(label.split(' ').next().unwrap().to_owned(), json!(round_dp(b - a, 5)));
        }
        y = top + h + 14;
    }
    for q in 0..=4 {
        sheet.fill(x0 + q * (w - 1) / 4, 338, 1, y - 338, [150, 150, 150]);
        sheet.text(x0 + q * (w - 1) / 4 - 8, y, &format!("{}%", 25 * q), 1, [30, 50, 55]);
    }
    sheet.save(file)?;
    let support: Vec<usize> = (0..N).map(|k| feet.iter().filter(|f| planted(events, f, k as f64 / N as f64)).count()).collect();
    Ok(json!({"image": file, "pelvis": pelvis, "chest": chest, "samples": N + 1, "viewMagnification": MAG,
        "rangeMetres": ranges, "supportCount": {"min": support.iter().min(), "max": support.iter().max()},
        "drift": "removed: first-to-last travel (root motion or in-place gait)"}))
}

/// Selected body-transfer evidence from one exported clip, without an
/// aggregate playback inspection or quality judgment.
pub fn body_transfer_clip(
    glb: &gb_render::GlbAsset,
    recipe: &Recipe,
    name: &str,
    file: &Path,
) -> Result<Value> {
    let d=glb.animation_duration(name).ok_or_else(||anyhow::anyhow!("no clip {name:?}"))?;
    let (lo,hi)=glb.scene(0,None,0.,false)?.bounds();
    let meta=&glb.glb.json["scenes"][0]["extras"]["globberator"]["clips"][name];
    let events=gb_core::json::arr(meta,"events");
    let mut feet:Vec<_>=events.iter().filter_map(|e|e["foot"].as_str()).collect();
    feet.sort();
    feet.dedup();
    body_transfer(glb,recipe,name,d,events,&feet,lo,hi,file)
}

pub fn inspect(
    recipe: &Recipe,
    path: &Path,
    out: &Path,
    clips: Option<Vec<String>>,
    video: bool,
) -> Result<Value> {
    let source = Source::from_glb(path, 0)?;
    let Source::Glb { glb, .. } = &source else {
        unreachable!()
    };
    let names = clips.unwrap_or_else(|| glb.animation_names());
    ensure!(!names.is_empty(), "no clips to inspect");
    gb_core::file_access::create_dir_all(out)?;
    let mut results = vec![];
    let opts = Options {
        width: 360,
        height: 240,
        ground: true,
        ..Default::default()
    };
    let rest = glb.scene(0, None, 0., false)?;
    let (lo, hi) = rest.bounds();
    let joints = glb.joint_transforms(None, 0.)?;
    let trunk = gb_core::json::arr(recipe.get("rig"), "spine")
        .first()
        .and_then(|b| b["name"].as_str())
        .unwrap_or("pelvis");
    let carrier = joints
        .iter()
        .position(|j| j.name == trunk)
        .or_else(|| joints.iter().position(|j| j.name == "root"));
    let mass = crate::behavior::rest_mass_center(glb, recipe)?
        .zip(carrier)
        .map(|((p, source), j)| (j, sub(p, joints[j].position), source));
    for (i, name) in names.iter().enumerate() {
        let d = source.duration(name)?;
        let meta = &glb.glb.json["scenes"][0]["extras"]["globberator"]["clips"][name];
        let events = gb_core::json::arr(meta, "events");
        let mut feet: Vec<_> = events.iter().filter_map(|e| e["foot"].as_str()).collect();
        feet.sort();
        feet.dedup();
        let h=feet.len().checked_mul(20).and_then(|n|n.checked_add(36)).ok_or_else(||anyhow::anyhow!("support plot: {} feet exceeds addressable height; reduce the review",feet.len()))?;
        gb_render::picture_size::picture(720,h,"support plot")?;
        let mut plot = Image::new(720,h,[247,248,248]);
        plot.text(
            10,
            8,
            "SUPPORT   0%                                      100%",
            2,
            [30, 50, 55],
        );
        for (row, foot) in feet.iter().enumerate() {
            plot.text(8, 32 + 20 * row, foot, 1, [30, 50, 55]);
            for k in 0..560 {
                if planted(events, foot, k as f64 / 560.) {
                    plot.fill(140 + k, 30 + 20 * row, 1, 12, [25, 139, 130]);
                }
            }
        }
        let chart = out.join(format!("phase-{i}.png"));
        plot.save(&chart)?;
        let mut seams = crate::seams::Seams::new(glb, &rest)?;
        for k in 0..=16 {
            let time = k as f64 * d / 16.;
            seams.observe(&glb.scene(0, Some(name), time, false)?, time)?;
        }
        let mut tiles = vec![];
        let mut videos = vec![];
        for view in ["side", "three_quarter"] {
            let cam = camera_for(view, lo, hi, None, None, 1.5);
            for k in 0..4 {
                let phase = k as f64 / 4.;
                let scene = glb.scene(0, Some(name), phase * d, false)?;
                let mut img = render(&scene.meshes, &cam, &opts);
                if let Some((index, offset, _)) = mass {
                    let pose = glb.joint_transforms(Some(name), phase * d)?;
                    let joint = &pose[index];
                    let center = joint
                        .basis
                        .iter()
                        .zip(offset)
                        .fold(joint.position, |p, (&axis, weight)| {
                            add(p, scale(axis, weight))
                        });
                    crate::inspect::ring(&mut img, &cam, center, [255, 206, 55]);
                }
                for foot in &feet {
                    if planted(events, foot, phase) {
                        if let Some(p) = scene.joint(&format!("socket_{foot}")) {
                            crate::inspect::ring(&mut img, &cam, p, [50, 244, 201]);
                        }
                    }
                }
                tiles.push((format!("{view}  {}%", 25 * k), img));
            }
            if video {
                let file = out.join(format!("clip-{i}-{view}.mp4"));
                render_video(
                    &source,
                    &file,
                    std::slice::from_ref(name),
                    view,
                    d,
                    30.,
                    720,
                    480,
                    true,
                )?;
                videos.push(file);
            }
        }
        let sheet = out.join(format!("support-{i}.png"));
        contact_sheet(
            &tiles,
            4,
            Some(if mass.is_some() {
                "Mint = stance socket    Gold = estimated mass center"
            } else {
                "Mint = stance socket    Mass center unavailable"
            }),
        )?
        .save(&sheet)?;
        let body = body_transfer(glb, recipe, name, d, events, &feet, lo, hi, &out.join(format!("body-{i}.png")))?;
        results.push(json!({"clip":name,"skinBoundaries":seams.report(),"sheet":sheet,"phasePlot":chart,"bodyTransfer":body,"videos":videos,"massCenterSource":mass.map(|(_,_,s)|s)}));
    }
    let report = json!({"contactSheet":results[0]["sheet"],"playback":results,"behavior":crate::behavior::report(glb,recipe)?});
    gb_core::file_access::write(
        out.join("playback.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(report)
}
