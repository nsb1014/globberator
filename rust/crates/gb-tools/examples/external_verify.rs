//! Custodian-only check. Never rebuild an author's recipe or write a public score.
use anyhow::{ensure, Context, Result};
use gb_render::scene::GlbAsset;
use gb_tools::{benchmark as bench, gates, motion_audit};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{env, fs};

fn main() -> Result<()> {
    let args: Vec<_> = env::args().collect();
    ensure!(
        (4..=5).contains(&args.len()),
        "external_verify GLB EXPECTED_SHA256 BRIEF [BLIND_DIR]"
    );
    let bytes = fs::read(&args[1])?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    ensure!(hash == args[2], "delivery digest mismatch");
    let brief: Value = serde_json::from_slice(&fs::read(&args[3])?)?;
    let glb = GlbAsset::load(&bytes)?;
    let rest = glb.scene(0, None, 0., false)?;
    let (lo, hi) = rest.bounds();
    let length = hi[2] - lo[2];
    ensure!(length > 1e-9 && length.is_finite(), "invalid length");
    let actions: Vec<String> = serde_json::from_value(brief["actions"].clone())?;
    ensure!(
        actions.first().is_some_and(|s| s == "idle"),
        "idle must be first"
    );
    let gates = gates::export_clip_gates(&glb, &actions)?;
    let mut ok = gates["structure"].as_array().is_some_and(Vec::is_empty);
    let mut clips = vec![];
    for name in &actions {
        let d = glb.animation_duration(name).context("missing clip")?;
        ensure!(d > 0. && d.is_finite(), "bad duration");
        let keys = motion_audit::key_times(&glb, name)?;
        let mut times: Vec<_> = keys
            .iter()
            .step_by((keys.len() / 12).max(1))
            .copied()
            .collect();
        times.extend([0., d / 2., d]);
        for &t in &times {
            let scene = glb.scene(0, Some(name), t, false)?;
            ensure!(
                scene
                    .meshes
                    .iter()
                    .all(|m| m.positions.iter().all(|x| x.is_finite())),
                "nonfinite playback"
            );
        }
        let gate = &gates["clips"][name];
        ok &= gate["pass"] == true;
        clips.push(json!({"action":name,"samples":times.len(),"duration":d,"gate":gate}));
    }
    let mut measurements = vec![];
    for a in brief["acceptance"].as_array().context("acceptance")? {
        let r: [f64; 2] = serde_json::from_value(a["range"].clone())?;
        let tol = a["tolerance"].as_f64().context("tolerance")?;
        ensure!(r[0] <= r[1] && tol >= 0., "bad range or tolerance");
        let value = match a["id"].as_str() {
            Some("height_to_length") => (hi[1] - lo[1]) / length,
            Some("ground_contacts") => {
                let refs: Vec<_> = actions.iter().map(String::as_str).collect();
                let clip = bench::locomotion_action(&refs).context("missing locomotion")?;
                bench::support_protocol(&glb, &clip, &rest, length, bench::SUPPORT_SAMPLES, 0.)?
                    ["count"]
                    .as_f64()
                    .context("support count")?
            }
            _ => anyhow::bail!("unknown measure"),
        };
        let pass = value.is_finite() && bench::within(value, &r, tol);
        ok &= pass;
        measurements.push(json!({"id":a["id"],"value":value,"pass":pass}));
    }
    ensure!(!measurements.is_empty(), "missing measures");
    if let Some(dir) = args.get(4).filter(|_| ok) {
        let out = std::path::Path::new(dir);
        fs::create_dir(out)?;
        let mut clay = rest;
        let neutral = |s: &mut gb_render::Scene| {
            for m in &mut s.meshes {
                m.colors = vec![0.48; m.positions.len()];
                m.textures = None;
                m.heat = None;
            }
        };
        neutral(&mut clay);
        let opts = gb_render::Options {
            width: 640,
            height: 420,
            supersample: 1,
            ..Default::default()
        };
        let camera = |name: &str| gb_render::camera_for(name, lo, hi, None, None, 640. / 420.);
        let mut cam = camera("side");
        let radius = gb_core::len(gb_core::sub(hi, lo)) * 2.1;
        for i in 0..24 {
            let angle = std::f64::consts::TAU * (i as f64) / 24.;
            cam.eye = gb_core::add(
                cam.target,
                gb_core::scale([angle.sin(), 0.19, angle.cos()], radius),
            );
            gb_render::render(&clay.meshes, &cam, &opts)
                .save(&out.join(format!("orbit_{i:02}.png")))?;
        }
        for c in brief["cameras"].as_array().context("cameras")? {
            let view = c.as_str().context("camera")?;
            ensure!(
                matches!(view, "front" | "side" | "three_quarter" | "top"),
                "unknown view"
            );
            gb_render::render(&clay.meshes, &camera(view), &opts)
                .save(&out.join(format!("view_{view}.png")))?;
        }
        for (i, name) in actions.iter().enumerate() {
            let d = glb.animation_duration(name).context("duration")?;
            for n in 0..12 {
                let mut pose = glb.scene(0, Some(name), d * n as f64 / 12., false)?;
                neutral(&mut pose);
                gb_render::render(&pose.meshes, &camera("side"), &opts)
                    .save(&out.join(format!("action_{i:02}_{n:02}.png")))?;
            }
        }
    }
    println!(
        "{}",
        json!({"glb_sha256":hash,"automatic":ok,"measurements":measurements,"clips":clips,"structure":gates["structure"]})
    );
    Ok(())
}
