//! Ground support sheets and playback use the actual exported skin.
use crate::render::{render_video, Source};
use anyhow::{ensure, Result};
use gb_core::{math::*, Recipe};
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
    std::fs::create_dir_all(out)?;
    let mut results = vec![];
    let opts = Options {
        width: 360,
        height: 240,
        ground: true,
        ..Default::default()
    };
    let rest = glb.scene(0, None, 0., false)?;
    let (lo, hi) = rest.bounds();
    for (i, name) in names.iter().enumerate() {
        let d = source.duration(name)?;
        let meta = &glb.glb.json["scenes"][0]["extras"]["globberator"]["clips"][name];
        let events = gb_core::json::arr(meta, "events");
        let mut feet: Vec<_> = events.iter().filter_map(|e| e["foot"].as_str()).collect();
        feet.sort();
        feet.dedup();
        let mut plot = Image::new(720, 36 + 20 * feet.len(), [247, 248, 248]);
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
        let mut tiles = vec![];
        let mut videos = vec![];
        for view in ["side", "three_quarter"] {
            let cam = camera_for(view, lo, hi, None, None, 1.5);
            for k in 0..4 {
                let phase = k as f64 / 4.;
                let scene = glb.scene(0, Some(name), phase * d, false)?;
                let mut img = render(&scene.meshes, &cam, &opts);
                let mut center = [0.; 3];
                let mut count = 0;
                for p in scene
                    .meshes
                    .iter()
                    .flat_map(|m| m.positions.chunks_exact(3))
                {
                    center = add(center, [p[0] as f64, p[1] as f64, p[2] as f64]);
                    count += 1;
                }
                if count > 0 {
                    crate::inspect::ring(
                        &mut img,
                        &cam,
                        scale(center, 1. / count as f64),
                        [255, 206, 55],
                    );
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
            Some("Mint: stance socket    Gold: vertex centroid (mass proxy)"),
        )
        .save(&sheet)?;
        results.push(json!({"clip":name,"sheet":sheet,"phasePlot":chart,"videos":videos}));
    }
    let report = json!({"contactSheet":results[0]["sheet"],"playback":results,"behavior":crate::behavior::report(glb,recipe)?});
    std::fs::write(
        out.join("playback.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(report)
}
