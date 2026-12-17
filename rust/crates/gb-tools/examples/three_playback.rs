//! Headless parity check for the animated, single-skin GLBs the engine writes.
//! Also used by the showcase integration test. No Node dependency in gb-cli.
use anyhow::{ensure, Context, Result};
use gb_render::GlbAsset;
use serde_json::json;
use std::{io::Write, path::Path, process::{Command, Stdio}};

pub const TOOLS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools");

fn times(asset: &GlbAsset, animation: &serde_json::Value) -> Result<Vec<f64>> {
    let mut keys = Vec::new();
    for sampler in animation["samplers"].as_array().context("missing samplers")? {
        let index = sampler["input"].as_u64().context("missing time accessor")? as usize;
        keys.extend(asset.glb.read(index)?.0);
    }
    ensure!(keys.iter().all(|t| t.is_finite() && *t >= 0.), "invalid key time");
    keys.sort_by(f64::total_cmp);
    keys.dedup();
    let last = *keys.last().context("empty animation")?;
    // Spread the check across long clips. Always interpolate between actual
    // neighboring keys, not between the two distant keys of a coarse sample.
    let intervals = keys.len() - 1;
    let count = intervals.min(32);
    let mut samples = Vec::new();
    for i in 0..count {
        let k = i * (intervals - 1) / (count - 1).max(1);
        samples.extend([keys[k], (keys[k] + keys[k + 1]) * 0.5]);
    }
    samples.push(last);
    Ok(samples)
}

fn samples(asset: &GlbAsset, mut out: impl Write) -> Result<()> {
    let meshes = asset.mesh_nodes();
    let doc = &asset.glb.json;
    let joints = doc["skins"][0]["joints"].as_array().context("missing skin")?;
    let clips = doc["animations"].as_array().context("missing animations")?;
    ensure!(!meshes.is_empty() && !joints.is_empty() && !clips.is_empty(), "nothing to compare");
    for clip in clips {
        let name = clip["name"].as_str().context("unnamed animation")?;
        for time in times(asset, clip)? {
            writeln!(out, "{}", frame(asset, name, time)?)?;
        }
    }
    Ok(())
}

fn frame(asset: &GlbAsset, name: &str, time: f64) -> Result<serde_json::Value> {
    let meshes = asset.mesh_nodes();
    let joints = asset.glb.json["skins"][0]["joints"].as_array().context("missing skin")?;
    let mut lods = Vec::new();
    let mut bones = Vec::new();
    for (lod, (node, _)) in meshes.iter().enumerate() {
        let scene = asset.scene(lod, Some(name), time, false)?;
        if lod == 0 {
            for joint in joints {
                let id = joint.as_u64().context("invalid joint")? as usize;
                bones.push(scene.joints[id].1);
            }
        }
        ensure!(scene.meshes.len() == 1, "expected one primitive per LOD");
        let positions = &scene.meshes[0].positions;
        let n = positions.len() / 3;
        ensure!(n > 0, "empty LOD {lod}");
        let count = n.min(128);
        let vertices: Vec<_> = (0..count).map(|i| {
            let v = i * (n - 1) / (count - 1).max(1);
            (v, &positions[3 * v..3 * v + 3])
        }).collect();
        lods.push(json!({"node":node, "count":n, "vertices":vertices}));
    }
    Ok(json!({"clip":name, "time":time, "bones":bones, "lods":lods}))
}

fn runtime(path: &Path) -> Command {
    let mut cmd = Command::new("node");
    cmd.arg(Path::new(TOOLS).join("three_playback.mjs"))
        .arg(path)
        .stdin(Stdio::piped());
    cmd
}

// Perturb a real reference vertex only. An import failure or incomplete
// clip list must not count as detecting this deliberate playback mismatch.
#[cfg(test)]
pub fn check_rejection(path: &Path) -> Result<()> {
    let asset = GlbAsset::load(&std::fs::read(path)?)?;
    let clip = &asset.glb.json["animations"][0];
    let mut row = frame(&asset, clip["name"].as_str().unwrap(), times(&asset, clip)?[1])?;
    let x = &mut row["lods"][0]["vertices"][0][1][0];
    *x = json!(x.as_f64().unwrap() + 0.01);
    let mut child = runtime(path).stderr(Stdio::piped()).spawn()?;
    writeln!(child.stdin.take().unwrap(), "{row}")?;
    let output = child.wait_with_output()?;
    let error = String::from_utf8_lossy(&output.stderr);
    ensure!(!output.status.success() && error.contains("vertex 0:") && error.contains("m exceeds"), "expected vertex mismatch, got {error}");
    Ok(())
}

pub fn check(path: &Path) -> Result<()> {
    let asset = GlbAsset::load(&std::fs::read(path)?)?;
    let mut child = runtime(path)
        .spawn().context("start Node for Three.js playback")?;
    let sent = samples(&asset, child.stdin.take().unwrap());
    let status = child.wait()?;
    ensure!(status.success(), "Three.js failed for {}: {status}", path.display());
    sent
}

#[cfg(not(test))]
fn main() -> Result<()> {
    let paths = std::env::args_os().skip(1);
    ensure!(paths.len() > 0, "expected FILE.glb [MORE.glb ...]");
    for path in paths {
        check(Path::new(&path)).with_context(|| format!("playback of {path:?}"))?;
    }
    Ok(())
}
