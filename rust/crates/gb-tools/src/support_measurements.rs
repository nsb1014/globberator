//! Explicitly selected exported support marker measurements, without gates.
use anyhow::Result;
use crate::behavior::ground::GroundFrame;
use gb_core::{json as j, math::*, Recipe};
use gb_render::scene::GlbAsset;
use serde_json::{json,Value};
use std::collections::HashMap;

pub fn measure(glb: &GlbAsset, recipe: Option<&Recipe>, only: Option<&str>) -> Result<Value> {
    let names = only.map(|n|vec![n.to_owned()]);
    measure_selected(glb,recipe,names.as_deref())
}

pub(crate) fn measure_selected(glb: &GlbAsset, recipe: Option<&Recipe>, only: Option<&[String]>) -> Result<Value> {
    let anims = glb.glb.json["animations"].as_array().cloned().unwrap_or_default();
    if let Some(names)=only { for name in names { anyhow::ensure!(anims.iter().any(|a|a["name"].as_str()==Some(name.as_str())),"no animation {name:?}"); } }
    let mut per = serde_json::Map::new();
    let positions = glb.joint_positions(None,0.)?;
    let joint_names: Vec<String> = positions.iter().map(|(n,_)|n.clone()).collect();
    let rest: HashMap<String,V3> = positions.into_iter().collect();
    let mut support_classification = serde_json::Map::new();
    for a in anims.iter().filter(|a| only.is_none_or(|names| a["name"].as_str().is_some_and(|name| names.iter().any(|n| n == name)))) {
        let name = a["name"].as_str().unwrap_or("").to_string();
        let meta = &a["extras"]["globberator"];
        let d = glb.animation_duration(&name).unwrap_or(0.0);
        let events = meta["events"].as_array().cloned().unwrap_or_default();
        let resolved = crate::support_markers::resolve(glb, &joint_names, &events)?;
        support_classification.insert(name.clone(), json!({"source":resolved.source,
            "supports":resolved.feet.iter().map(|f| &f.key).collect::<Vec<_>>(),
            "unresolvedEvents":resolved.unresolved_events,
            "unmeasuredSupports":resolved.unmeasured(),
            "note":if resolved.feet.is_empty() { Some("no identified support markers; foot slide and sink unmeasured") }
                else if resolved.feet.iter().any(|f| !f.measured()) { Some("some support markers are missing; those supports are unmeasured") } else { None }}));
        if resolved.missing_grounded_feet(meta, d) {
            support_classification.get_mut(&name).unwrap()["status"] = json!("unmeasured");
        }
        if meta["grounded"].as_bool() == Some(false) {
            per.insert(name, json!({"grounded": false}));
            continue;
        }
        if resolved.feet.is_empty() {
            per.insert(name, json!({}));
            continue;
        }
        let travel = GroundFrame::new(meta);
        let n = ((d * 60.0).round() as usize).max(8);
        let mut times: Vec<f64> = (0..=n).map(|i| d * i as f64 / n as f64).collect();
        // Every key too: a dip one key long can fall between even samples.
        times.extend(crate::motion_audit::key_times(glb, &name)?.into_iter().filter(|t| (0. ..=d).contains(t)));
        times.extend(j::ground_moments(meta).into_iter().filter(|t| (0. ..=d).contains(t)));
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let samples: Vec<HashMap<String, V3>> = times.iter().map(|&t| glb.joint_positions(Some(&name), t).map(|v| v.into_iter().collect())).collect::<Result<_>>()?;
        let ground = |p: V3, t: f64| travel.point(p, t, d);
        let mut clip = serde_json::Map::new();
        let ground_sampled = times.iter().any(|&t| j::on_ground(meta, t));
        for foot in &resolved.feet {
            let key = foot.key.as_str();
            if !foot.measured() {
                clip.insert(key.to_string(), json!({"measured":false,"slide":null,"sink":null,"groundSampled":ground_sampled,
                    "rolling":foot.rolling(),"markers":foot.anchors(),"sole":foot.sole,
                    "missingMarkers":foot.missing_markers,"units":"m",
                    "note":"support markers are missing; slide and sink unmeasured"}));
                continue;
            }
            let explicit = meta["supportIntent"] == "explicit";
            let has_events = explicit || events.iter().any(|e| e["type"] == "footdown" || e["type"] == "footup");
            let mut marks: Vec<(f64, bool)> = events.iter().filter(|e| e["foot"] == key && matches!(e["type"].as_str(), Some("footdown" | "footup")))
                .filter_map(|e| Some((e["phase"].as_f64().filter(|p| (0. ..=1.).contains(p))?, e["type"] == "footdown"))).collect();
            marks.sort_by(|a, b| a.0.total_cmp(&b.0));
            let looping = meta["loop"].as_bool() != Some(false);
            // Stance windows from footdown to the next footup, shrunk a little at each
            // end. Loops wrap; one-shot clips run from the start or to the end.
            let mut windows: Vec<(f64, f64)> = vec![];
            if marks.is_empty() && !explicit { windows.push((0.0, 1.0)); }
            for (i, &(ph, down)) in marks.iter().enumerate() {
                if !down { continue; }
                let next_up = if looping { (1..=marks.len()).map(|k| marks[(i + k) % marks.len()]).find(|m| !m.1).map(|m| m.0) }
                    else { marks[i + 1..].iter().find(|m| !m.1).map(|m| m.0) };
                // Unwrapped: a lift-off before the touchdown is in the next cycle.
                windows.push(match next_up { Some(up) => (ph + 0.02, if up <= ph { up + 1.0 } else { up } - 0.02), None if looping => (ph + 0.02, ph + 0.98), None => (ph + 0.02, 1.0) });
            }
            if !looping { if let Some(first) = marks.first() { if !first.1 { windows.push((0.0, first.0 - 0.02)); } } }
            let window_of = |ph: f64| -> Option<usize> {
                if !has_events { return Some(0); }
                windows.iter().position(|&(a, b)| (ph >= a && ph <= b) || (looping && ph + 1.0 >= a && ph + 1.0 <= b))
            };
            let rolling = foot.rolling();
            let points = foot.anchors();
            let mut slide: Option<(f64,usize)> = None;
            let mut lowest: Option<(f64,usize)> = None;
            let mut ground_samples=0;
            // Group samples by window, anchor each point at the window's middle sample.
            // Each time on the ground has its own anchors.
            let mut groups: Vec<((usize, usize), Vec<usize>)> = vec![];
            for (i, &t) in times.iter().enumerate() {
                let ph = t / d.max(1e-9);
                let Some(span) = j::ground_span(meta, t) else { continue };
                ground_samples+=1;
                for m in foot.sole.iter().chain(&points) { if let Some(p) = samples[i].get(m) { if lowest.is_none_or(|(y,_)| p[1]<y) { lowest=Some((p[1],i)); } } }
                let Some(w) = window_of(ph).map(|w| (w, span)) else { continue };
                match groups.last_mut() { Some(g) if g.0 == w && *g.1.last().unwrap() + 1 == i => g.1.push(i), _ => groups.push((w, vec![i])) }
            }
            for (_, idx) in &groups {
                let half = 0.5 * (times[idx[0]] + times[idx[idx.len() - 1]]);
                let mid = *idx.iter().min_by(|a, b| (times[**a] - half).abs().total_cmp(&(times[**b] - half).abs())).unwrap();
                let anchors: Vec<Option<V3>> = points.iter().map(|m| samples[mid].get(m).map(|p| ground(*p, times[mid]))).collect();
                for &i in idx {
                    let t = times[i];
                    let s = points.iter().zip(&anchors).filter_map(|(m, a)| Some(len(sub(ground(*samples[i].get(m)?, t), (*a)?)))).fold(f64::INFINITY, f64::min);
                    if s.is_finite() && slide.is_none_or(|(max,_)|s>max) { slide=Some((s,i)); }
                }
            }
            clip.insert(key.to_string(), json!({"measured":ground_sampled,"groundSampled":ground_sampled,
                "slide":slide.map(|(v,_)|round_dp(v,5)), "sink":lowest.map(|(y,_)|round_dp((-y).max(0.),5)), "rolling":rolling,
                "groundSamples":ground_samples,"slideSamples":groups.iter().map(|(_,idx)|idx.len()).sum::<usize>(),
                "stanceSource":if has_events {"declared footfall windows"} else {"stationary assumption"},
                "markers":points,"sole":foot.sole,"units":"m",
                "slideFrame":slide.map(|(_,i)|i),"sinkFrame":lowest.map(|(_,i)|i),
                "slideTime":slide.map(|(_,i)|times[i]),"sinkTime":lowest.map(|(_,i)|times[i]),
                "intervalSeconds":d/n as f64}));
            if slide.is_none() {
                clip[key]["note"] = json!("no measured support window; slide unmeasured");
            }
        }
        per.insert(name, Value::Object(clip));
    }
    for l in recipe.into_iter().flat_map(|r|r.limbs()) {
        if !j::s(l,"role").unwrap_or("").contains("leg"){continue;}
        let uid=j::s(l,"uid").unwrap_or("");
        let segs=j::arr(l,"segments");
        for suffix in ["","_L","_R"] {
            let key=format!("{uid}{suffix}");
            let names=(0..segs.len()).map(|i|l["joints"][i].as_str().map(String::from).unwrap_or_else(||i.to_string()))
                .chain(std::iter::once(j::s(l,"terminal").unwrap_or("end").to_string()));
            let Some(points)=names.map(|n|rest.get(&format!("{uid}_{n}{suffix}")).copied()).collect::<Option<Vec<_>>>()else{continue};
            let length:f64=points.windows(2).map(|p|len(sub(p[1],p[0]))).sum();
            if length<1e-8{continue;}
            for clip in per.values_mut(){
                if let Some(row)=clip.get_mut(&key){
                    row["legLengthM"]=json!(length);
                    row["slideOfLeg"]=json!(row["slide"].as_f64().map(|v|v/length));
                    row["sinkOfLeg"]=json!(row["sink"].as_f64().map(|v|v/length));
                }
            }
        }
    }
    Ok(json!({"clips":per,"supportClassification":support_classification,
        "scope":"support marker positions only: 60 Hz plus every animation key and declared ground boundaries; stance anchor mid-window, minimum movement among rolling anchors; slide in recorded ground frame, sink of marker height; not skin contact or continuous clearance"}))
}


#[cfg(test)]
mod tests {
    use super::*;
    use gb_gltf::{Animation,Channel,Document,Joint,MeshData,Material,Track};

    /// One foot that slides and sinks 0.1 for a moment around 0.806 s and
    /// again, somewhere else, around 1.206 s. Both fall between the 60 Hz samples.
    fn stepping(bad: bool, spans: Value) -> Value {
        let y = if bad { -0.1 } else { 0.0 };
        let doc = Document {
            scene_name: "step".into(),
            joints: vec![Joint { name: "root".into(), parent: None, rest: [0.; 3] }, Joint { name: "socket_fore_L".into(), parent: Some(0), rest: [0.; 3] }],
            meshes: vec![MeshData { name: "m".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.], normals: [0., 1., 0.].repeat(3), joints: vec![0; 12], weights: [1., 0., 0., 0.].repeat(3), indices: vec![0, 1, 2], ..Default::default() }],
            animations: vec![Animation { name: "haul".into(), weights: None, extras: Some(json!({"loop": false, "grounded": true, "groundTimes": spans})),
                tracks: vec![Track { joint: 1, times: vec![0., 0.801, 0.806, 0.811, 1.0, 1.201, 2.0], channel: Channel::Translation(vec![[0.; 3], [0.; 3], [if bad { 0.1 } else { 0. }, y, 0.], [0.; 3], [0.; 3], [0.5, 0., 0.], [0.5, 0., 0.]]) }] }],
            material: Material::Clay { name: "test".into(), roughness: 0.5 },
            scene_extras: Some(json!({"groundSupports":[{"key":"fore_L","sole":"socket_fore_L"}]})),
        };
        let glb = GlbAsset::load(&doc.to_glb().unwrap()).unwrap();
        measure(&glb,None,Some("haul")).unwrap()
    }

    #[test]
    fn a_short_time_on_the_ground_is_still_measured() {
        let bad = stepping(true, json!([[0.803, 0.809]]));
        let row = &bad["clips"]["haul"]["fore_L"];
        assert!(row["sink"].as_f64().unwrap() > 0.09 && row["slide"].as_f64().unwrap() > 0.03, "{bad}");
        assert!((row["sinkTime"].as_f64().unwrap() - 0.806).abs() < 1e-6, "{bad}");
        let good=stepping(false,json!([[0.803,0.809]]));
        let g=&good["clips"]["haul"]["fore_L"];
        assert!(g["slide"].as_f64().unwrap()<=0.01&&g["sink"].as_f64().unwrap()<=0.01,"{g}");
        // Even a stationary support has actual witness time in the measured span.
        for k in ["slideTime","sinkTime"] { assert!((0.803..=0.809).contains(&g[k].as_f64().unwrap()),"{g}"); }
        assert!(g["groundSamples"].as_u64().unwrap()>0 && g["slideSamples"].as_u64().unwrap()>0);
        // Two times on the ground, in two places. Neither slides.
        let two = stepping(false, json!([[0.803, 0.809], [1.203, 1.209]]));
        assert!(two["clips"]["haul"]["fore_L"]["slide"].as_f64().unwrap()<=0.01,"{two}");
        let both=stepping(false,json!([[0.803,1.209]]));
        assert!(both["clips"]["haul"]["fore_L"]["slide"].as_f64().unwrap()>0.01,"{both}");
    }

    #[test]
    fn a_foot_that_is_never_planted_is_not_said_to_hold_still() {
        let lifted = |down: bool| {
            let mut doc = json!({"foot": "fore_L"});
            doc["type"] = json!(if down { "footdown" } else { "footup" });
            doc["phase"] = json!(0.0);
            doc
        };
        let reading = |events: Value| {
            let doc = Document {
                scene_name: "air".into(),
                joints: vec![Joint { name: "root".into(), parent: None, rest: [0.; 3] }, Joint { name: "socket_fore_L".into(), parent: Some(0), rest: [0.; 3] }],
                meshes: vec![MeshData { name: "m".into(), positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.], normals: [0., 1., 0.].repeat(3), joints: vec![0; 12], weights: [1., 0., 0., 0.].repeat(3), indices: vec![0, 1, 2], ..Default::default() }],
                animations: vec![Animation { name: "haul".into(), weights: None, extras: Some(json!({"loop": false, "events": events, "groundTimes": [[0.5, 1.0]]})),
                    tracks: vec![Track { joint: 1, times: vec![0., 2.], channel: Channel::Translation(vec![[0.; 3], [0.; 3]]) }] }],
                material: Material::Clay { name: "test".into(), roughness: 0.5 },
                scene_extras: None,
            };
            measure(&GlbAsset::load(&doc.to_glb().unwrap()).unwrap(),None,Some("haul")).unwrap()["clips"]["haul"]["fore_L"].clone()
        };
        let up = reading(json!([lifted(false)]));
        assert!(up["slide"].is_null() && up["note"].is_string() && up["sink"] == 0.0, "{up}");
        assert_eq!(reading(json!([lifted(true)]))["slide"], 0.0);
    }

}
