//! Actions of a body without a spine, on the arms its shapes make.
use crate::{Channel, Clip, Track};
use crate::anim::record::direct::Direct;
use anyhow::{ensure, Context, Result};
use gb_core::{json as j, math::*, Recipe};
use gb_rig::Asset;
use serde_json::{json, Value};
use std::f64::consts::TAU;
/// What a spineless body does, from `motion.locomotion`. A rigid body has no
/// arms to move.
fn stroke(r: &Recipe) -> Option<&'static str> {
    if r.get("body")["params"]["rigid"] == true {
        return None;
    }
    match j::s(r.get("motion"), "locomotion") {
        Some("pulse") => Some("pulse"),
        Some("crawl") => Some("crawl"),
        Some("paddling") => Some("swim"),
        _ => None,
    }
}
fn direct_spec(v: &Value) -> bool {
    crate::capability::authored(v) || v.get("overlay").is_some()
}

pub fn actions(r: &Recipe) -> Vec<String> {
    let mut names = vec!["idle".into()];
    names.extend(stroke(r).map(str::to_string));
    let clips = r.get("motion")["clips"].as_object();
    names.extend(clips.into_iter().flatten().filter(|(k, v)| direct_spec(v) && !names.contains(k)).map(|(k, _)| k.clone()).collect::<Vec<_>>());
    names
}
pub fn plan(asset: &Asset, r: &Recipe, only: Option<&[String]>, strict: bool) -> Result<Vec<Value>> {
    let m = r.get("motion");
    let available = actions(r);
    let names = crate::dispatch::selected_names(r, only)?;
    // An aquatic core floats for both its active stroke and its idle pose.
    // Other core families retain the normal ground check.
    let grounded = !matches!(stroke(r), Some("pulse" | "swim"));
    let fps = j::f(m, "fps", 30.);
    ensure!((1.0..=240.).contains(&fps), "invalid motion.fps");
    names.iter().map(|name|{
 let raw=&m["clips"][name];
 ensure!(direct_spec(raw) || raw.get("style").is_none(),
    "motion.clips.{name}.style: spineless core clips do not support procedural style controls; author direct tracks with from: rest");
 ensure!(available.contains(name) || direct_spec(raw),"unsupported core action {name}; author direct tracks with from: rest");
 if raw.get("copy").is_some() {
  crate::reuse::check_chain(r,name)?;
  let copy=crate::reuse::Copy::read(name,raw)?;
  let mut row=plan(asset,r,Some(std::slice::from_ref(&copy.of)),strict).with_context(||format!("motion.clips.{name}.copy"))?.remove(0);
  row["name"]=json!(name); row["unused"]=json!([]); row["reason"]=json!(format!("copy of {}",copy.of));
  row["duration"]=json!(row["duration"].as_f64().map(|t|copy.duration(t)));
  return Ok(row);
 }
 if direct_spec(raw) { return Ok(Direct::read(asset,name,raw,fps)?.report(name,fps,grounded)); }
 let unused:Vec<_>=m["clips"][name].as_object().into_iter().flat_map(|o|o.keys()).map(|k|format!("/motion/clips/{name}/{k}")).collect();
 ensure!(!strict||unused.is_empty(),"motion.unused {unused:?}");
 Ok(json!({"engine":"core","name":name,"grounded":grounded,"fps":fps,"unused":unused,"duration":if name=="idle"{3.}else{1.6}}))
 }).collect()
}
pub fn record(asset: &Asset, r: &Recipe, only: Option<&[String]>) -> Result<Vec<Clip>> {
    plan(asset, r, only, false)?
        .into_iter()
        .map(|dispatch| {
            let name = dispatch["name"].as_str().unwrap().to_string();
            let raw = &r.get("motion")["clips"][&name];
            if raw.get("copy").is_some() {
                let copy = crate::reuse::Copy::read(&name, raw)?;
                let from = record(asset, r, Some(std::slice::from_ref(&copy.of)))?.remove(0);
                let (mut clip, notes) = copy.make(asset, &name, &from, dispatch["fps"].as_f64().unwrap())?;
                clip.report["dispatch"] = dispatch;
                if !notes.is_empty() { clip.report["dispatch"]["diagnostics"] = json!(notes); }
                return Ok(clip);
            }
            if direct_spec(raw) {
                let fps = dispatch["fps"].as_f64().unwrap();
                let default_grounded = !matches!(stroke(r), Some("pulse" | "swim"));
                let mut clip = Direct::read(asset, &name, raw, fps)?.bake(asset,r,name,fps,default_grounded)?;
                clip.report["dispatch"] = dispatch;
                return Ok(clip);
            }
            let duration = dispatch["duration"].as_f64().unwrap();
            let n = (duration * dispatch["fps"].as_f64().unwrap())
                .round()
                .max(4.) as usize;
            let times = (0..=n)
                .map(|i| (duration * i as f64 / n as f64) as f32)
                .collect();
            let mut tracks = vec![];
            let mut rotate = |id: &str, axis: V3, angle: f64, phase: f64| {
                let keys = (0..=n)
                    .map(|i| {
                        quat_axis_angle(
                            axis,
                            angle * ((TAU * (i % n) as f64 / n as f64 + phase).sin() - phase.sin()),
                        )
                        .map(|x| x as f32)
                    })
                    .collect();
                tracks.push(Track {
                    bone: asset.bone_index[id],
                    channel: Channel::Rotation(keys),
                });
            };
            if name == "idle" {
                rotate("core", [0., 1., 0.], 0.018, 0.)
            } else {
                for (i, s) in asset.layout.sockets.iter().enumerate() {
                    let (angle, phase) = match name.as_str() {
                        "crawl" => (0.12, TAU * i as f64 / asset.layout.sockets.len() as f64),
                        "pulse" => (0.25, 0.),
                        _ => (0.34, 0.),
                    };
                    rotate(&s.owner, cross(s.normal, [0., 1., 0.]), angle, phase);
                }
            }
            let grounded = dispatch["grounded"].as_bool().unwrap();
            Ok(Clip {
                name,
                duration,
                times,
                tracks,
                report: json!({"engine":"core","dispatch":dispatch,"loop":true,"grounded":grounded}),
                shapes: vec![],
                glides: vec![], before: None, dents: vec![], pressed: vec![], skin_anchor_triangles: vec![], settle_pressure: vec![],
            })
        })
        .collect()
}
