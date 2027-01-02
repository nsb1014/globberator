//! Resolve the real support markers embedded by the exporter. A side suffix
//! says nothing about a socket's purpose. On an older or external file, only
//! clip footfall events with usable phases or a heel/toe pair identify a foot.
use anyhow::{ensure, Result};
use gb_core::{diagnostic::Diagnostic,json as j};
use gb_render::scene::GlbAsset;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};

#[derive(Debug, Deserialize)]
pub(crate) struct Support {
    pub key: String,
    pub sole: Option<String>,
    pub heel: Option<String>,
    pub toe: Option<String>,
    #[serde(default)]
    pub extra: Vec<String>,
    /// A valid descriptor may refer to absent nodes in a damaged export.
    #[serde(skip)]
    pub missing_markers: Vec<String>,
}

impl Support {
    pub fn measured(&self) -> bool { self.missing_markers.is_empty() }

    pub fn rolling(&self) -> bool { self.heel.is_some() && self.toe.is_some() }

    /// The contact points that can anchor a rolling or flat foot; retain the
    /// existing heel-or-toe rolling allowance (extra points cannot loosen it).
    pub fn anchors(&self) -> Vec<String> {
        if let (Some(heel), Some(toe)) = (&self.heel, &self.toe) {
            vec![heel.clone(), toe.clone()]
        } else { self.sole.iter().cloned().collect() }
    }

    /// Independent audit of the complete named contact patch.
    pub fn points(&self) -> Vec<String> {
        self.anchors().into_iter().chain(self.extra.iter().cloned()).collect()
    }
}

pub(crate) struct Supports {
    /// Explicit empty metadata differs from an old file with unknown supports.
    pub source: &'static str,
    pub feet: Vec<Support>,
    pub unresolved_events: Vec<String>,
}

pub(crate) const NO_FEET_NOTE: &str = "No feet are marked, so foot slide wasn't measured.";

impl Supports {
    /// Native files omit grounded:true; their full clip metadata and frozen
    /// support list distinguish that convention from unknown external intent.
    pub fn missing_grounded_feet(&self, meta: &Value, duration: f64) -> bool {
        if !self.feet.is_empty() || meta["grounded"] == false || meta["groundIntent"] == "unspecified" || meta["groundAssumed"] == true { return false; }
        let known = meta["grounded"] == true || meta["groundTimes"].is_array()
            || (self.source == "exported anatomical supports" && meta["type"].is_string() && meta["loop"].is_boolean());
        known && (j::on_ground(meta, 0.) || j::on_ground(meta, duration)
            || j::ground_moments(meta).into_iter().any(|t| (0. ..=duration).contains(&t) && j::on_ground(meta, t)))
    }

    pub fn unmeasured(&self) -> Vec<Value> {
        self.feet.iter().filter(|f| !f.measured()).map(|f| json!({"key":f.key,"missingMarkers":f.missing_markers})).collect()
    }
}

pub(crate) fn resolve(glb: &GlbAsset, joint_names: &[String], events: &[Value]) -> Result<Supports> {
    let names: HashSet<&str> = joint_names.iter().map(String::as_str).collect();
    let scene = glb.glb.json["scene"].as_u64().unwrap_or(0) as usize;
    let metadata = &glb.glb.json["scenes"][scene]["extras"]["globberator"];
    let event_keys: BTreeSet<String> = events.iter().filter(|e| matches!(e["type"].as_str(), Some("footdown" | "footup")) &&
        e["phase"].as_f64().is_some_and(|p| (0. ..=1.).contains(&p)))
        .filter_map(|e| e["foot"].as_str().filter(|k| !k.is_empty()).map(str::to_owned)).collect();
    if let Some(raw) = metadata.get("groundSupports") {
        let path=format!("/scenes/{scene}/extras/globberator/groundSupports");
        let mut feet: Vec<Support> = serde_json::from_value(raw.clone()).map_err(|e|Diagnostic::error("support.descriptors","groundSupports",&path,e.to_string(),Some(raw.clone()),json!({"type":"array","items":{"type":"object","required":["key"],"properties":{"key":{"type":"string"},"sole":{"type":["string","null"]},"heel":{"type":["string","null"]},"toe":{"type":["string","null"]},"extra":{"type":"array","items":{"type":"string"}}}}})))?;
        let mut keys = HashSet::new();
        for (i,foot) in feet.iter_mut().enumerate() {
            let row=format!("{path}/{i}");
            ensure!(!foot.key.is_empty() && keys.insert(foot.key.as_str()), Diagnostic::error("support.duplicateKey",&foot.key,format!("{row}/key"),"support key is empty or repeated",Some(json!(foot.key)),json!({"type":"string","minLength":1,"uniqueAcrossSupports":true})));
            ensure!(foot.sole.is_some() && foot.heel.is_some() == foot.toe.is_some(),
                Diagnostic::error("support.markerPair",&foot.key,&row,"support needs sole and both or neither heel/toe",Some(raw[i].clone()),json!({"required":["sole"],"dependentRequired":{"heel":["toe"],"toe":["heel"]}})));
            for (field,name) in ["sole","heel","toe"].into_iter().zip([&foot.sole,&foot.heel,&foot.toe]).filter_map(|(k,v)|v.as_ref().map(|n|(k.to_string(),n)))
                .chain(foot.extra.iter().enumerate().map(|(k,n)|(format!("extra/{k}"),n))) {
                // An empty name is malformed metadata; a real name that no
                // longer resolves means this support cannot be measured.
                // Keep its descriptor intact instead of converting a rolling
                // contact to a sole or abandoning unrelated gate results.
                ensure!(!name.is_empty(), Diagnostic::error("support.emptyMarker",&foot.key,format!("{row}/{field}"),"marker name is empty",Some(json!(name)),json!({"type":"string","minLength":1})));
                if !names.contains(name.as_str()) { foot.missing_markers.push(name.clone()); }
            }
        }
        let unresolved_events = event_keys.into_iter().filter(|k| !keys.contains(k.as_str())).collect();
        return Ok(Supports { source: "exported anatomical supports", feet, unresolved_events });
    }

    // Older and external data: pair names unambiguously, including an
    // unsuffixed central support. Never infer a foot from a bare socket name.
    let mut keys = event_keys.clone();
    for name in joint_names {
        if let Some(key) = name.strip_prefix("contact_").and_then(|n| n.strip_suffix("_heel")).filter(|k| !k.is_empty()) {
            if names.contains(format!("contact_{key}_toe").as_str()) { keys.insert(key.to_owned()); }
        }
    }
    let mut unresolved_events = vec![];
    let mut feet = vec![];
    for key in keys {
        let present = |n: String| names.contains(n.as_str()).then_some(n);
        let sole = present(format!("socket_{key}"));
        let pair = present(format!("contact_{key}_heel")).zip(present(format!("contact_{key}_toe")));
        let (heel, toe, extra) = if let Some((heel, toe)) = pair {
            let prefix = format!("contact_{key}_");
            let mut extra: Vec<_> = joint_names.iter().filter(|k| k.strip_prefix(&prefix).is_some_and(|n| !n.is_empty() &&
                n.bytes().all(|c| c.is_ascii_alphanumeric()) && !matches!(n, "heel" | "toe"))).cloned().collect();
            extra.sort();
            (Some(heel), Some(toe), extra)
        } else { (None, None, vec![]) };
        if sole.is_none() && heel.is_none() {
            unresolved_events.push(key);
        } else {
            feet.push(Support { key, sole, heel, toe, extra, missing_markers: vec![] });
        }
    }
    Ok(Supports { source: "inferred from footfall events or paired heel/toe markers", feet, unresolved_events })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_ground_times_without_feet_are_unmeasured() {
        let native = Supports { source: "exported anatomical supports", feet: vec![], unresolved_events: vec![] };
        let external = Supports { source: "inferred from footfall events or paired heel/toe markers", feet: vec![], unresolved_events: vec![] };
        let native_clip = json!({"type":"action","loop":false});
        assert!(native.missing_grounded_feet(&native_clip, 1.));
        assert!(!external.missing_grounded_feet(&native_clip, 1.));
        assert!(!native.missing_grounded_feet(&json!({"type":"action","loop":false,"groundIntent":"unspecified"}), 1.));
        assert!(!native.missing_grounded_feet(&json!({"grounded":true,"groundAssumed":true}), 1.));
        assert!(external.missing_grounded_feet(&json!({"grounded":true}), 1.));
        assert!(!external.missing_grounded_feet(&json!({"grounded":false}), 1.));
        assert!(!external.missing_grounded_feet(&json!({"grounded":true,"groundTimes":[]}), 1.));
        assert!(!external.missing_grounded_feet(&json!({"groundTimes":[[1.1,1.2]]}), 1.));
        assert!(external.missing_grounded_feet(&json!({"groundTimes":[[0.421,0.422]]}), 1.));
    }
}
