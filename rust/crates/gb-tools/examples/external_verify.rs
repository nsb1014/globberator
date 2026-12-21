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

    let actions: Vec<String> = serde_json::from_value(brief["actions"].clone())?;
    ensure!(
        actions.first().is_some_and(|s| s == "idle"),
        "idle must be first"
    );
    let acceptance = brief["acceptance"].as_array().context("acceptance")?;
    ensure!(!acceptance.is_empty(), "missing measures");
    for a in acceptance {
        let r: [f64; 2] = serde_json::from_value(a["range"].clone())?;
        ensure!(
            r[0] <= r[1] && a["tolerance"].as_f64().is_some_and(|n| n >= 0.),
            "bad range or tolerance"
        );
        ensure!(
            matches!(
                a["id"].as_str(),
                Some("height_to_length" | "ground_contacts")
            ),
            "unknown measure"
        );
    }
    let decoded =
        GlbAsset::load(&bytes).and_then(|g| g.scene(0, None, 0., false).map(|rest| (g, rest)));
    let (glb, rest) = match decoded {
        Ok(pair) => pair,
        Err(e) => return failed(&hash, format!("GLB decode: {e:#}")),
    };
    let (lo, hi) = rest.bounds();
    let length = hi[2] - lo[2];
    if !length.is_finite() || length <= 1e-9 || !finite(&rest) {
        return failed(&hash, "invalid rest geometry".into());
    }
    let names = glb.animation_names();
    let present: Vec<_> = actions
        .iter()
        .filter(|n| names.contains(n))
        .cloned()
        .collect();
    let gates = match gates::export_clip_gates(&glb, &present) {
        Ok(v) => v,
        Err(e) => return failed(&hash, format!("export gates: {e:#}")),
    };
    let mut ok = gates["structure"].as_array().is_some_and(Vec::is_empty);
    let mut clips = vec![];
    for name in &actions {
        let gate = &gates["clips"][name];
        let mut clip = match playback(&glb, name) {
            Ok(v) => v,
            Err(e) => json!({"plays":false,"reason":format!("{e:#}")}),
        };
        clip["present"] = json!(present.contains(name));
        clip["action"] = json!(name);
        clip["gate"] = gate.clone();
        clip["pass"] = json!(clip["plays"] == true && gate["pass"] == true);
        ok &= clip["pass"] == true;
        clips.push(clip);
    }
    let mut measurements = vec![];
    for a in acceptance {
        let r: [f64; 2] = serde_json::from_value(a["range"].clone())?;
        let tol = a["tolerance"].as_f64().context("tolerance")?;
        let (value, detail) = if a["id"] == "height_to_length" {
            (
                Some((hi[1] - lo[1]) / length),
                json!({"length":length,"height":hi[1]-lo[1]}),
            )
        } else {
            let refs: Vec<_> = actions.iter().map(String::as_str).collect();
            let clip = bench::locomotion_action(&refs).context("missing locomotion")?;
            if !present.contains(&clip) {
                (None, json!({"reason":"missing locomotion clip"}))
            } else {
                match bench::support_protocol(
                    &glb,
                    &clip,
                    &rest,
                    length,
                    bench::SUPPORT_SAMPLES,
                    0.,
                ) {
                    Ok(p) => (p["count"].as_f64(), p),
                    Err(e) => (None, json!({"reason":format!("{e:#}")})),
                }
            }
        };
        let pass = value.is_some_and(|n| n.is_finite() && bench::within(n, &r, tol));
        ok &= pass;
        measurements.push(json!({"id":a["id"],"range":r,"tolerance":tol,"value":value,"detail":detail,"pass":pass}));
    }
    let audit = match motion_audit::audit(&glb, None, None, &Default::default()) {
        Ok(report) => {
            let mut counts = std::collections::BTreeMap::<String, usize>::new();
            for finding in report["findings"].as_array().into_iter().flatten() {
                *counts
                    .entry(finding["kind"].as_str().unwrap_or("unknown").into())
                    .or_default() += 1;
            }
            json!({"counts":counts})
        }
        Err(e) => json!({"diagnostic":format!("{e:#}")}),
    };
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
        json!({"glb_sha256":hash,"automatic":ok,"measurements":measurements,"clips":clips,"structure":gates["structure"],"motion_audit":audit})
    );
    Ok(())
}

fn failed(hash: &str, reason: String) -> Result<()> {
    println!(
        "{}",
        json!({"glb_sha256":hash,"automatic":false,"reason":reason,"clips":[],"measurements":[]})
    );
    Ok(())
}
fn finite(scene: &gb_render::Scene) -> bool {
    scene
        .meshes
        .iter()
        .all(|m| m.positions.iter().all(|x| x.is_finite()))
}
fn playback(glb: &GlbAsset, name: &str) -> Result<Value> {
    let d = glb
        .animation_duration(name)
        .context("missing required clip")?;
    ensure!(d > 0. && d.is_finite(), "invalid clip duration");
    let keys = motion_audit::key_times(glb, name)?;
    let mut times: Vec<_> = keys
        .iter()
        .step_by((keys.len() / 12).max(1))
        .copied()
        .collect();
    times.extend([0., d / 2., d]);
    // Include all frames required for the review packet.
    times.extend((0..12).map(|n| d * n as f64 / 12.));
    for &t in &times {
        ensure!(
            finite(&glb.scene(0, Some(name), t, false)?),
            "nonfinite playback at {t}"
        );
    }
    Ok(json!({"plays":true,"samples":times.len(),"duration":d}))
}
