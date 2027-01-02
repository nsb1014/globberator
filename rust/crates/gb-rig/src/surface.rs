//! Keep surface connectivity independent of skeletal parenting. Even an
//! unboned part can be meshed separately while following its host bone.
use anyhow::Result;
use gb_core::{diagnostic::Diagnostic, json, math::V3};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

#[derive(Default)]
pub(crate) struct Surfaces {
    // (first primitive in instance, shell). Shell 0 is the main clay field.
    starts: Vec<(usize, usize)>,
    hosts: HashMap<(String, String), usize>,
    names: Vec<String>,
    previous: Option<(String, String)>,
    ranges: HashMap<(String, String), Range<usize>>,
    mounts: HashMap<(String, String), (V3, String)>,
    pub continuous: HashSet<String>,
}

impl Surfaces {
    /// Record a boundary before a generator runs, so it includes its tips,
    /// subtractive primitives and everything else generated in this instance.
    pub fn begin(&mut self, item: &Value, suffix: &str, start: usize, list: &str, index: usize) -> Result<()> {
        let uid = json::s(item, "uid").unwrap();
        let host = json::s(item, "on").or_else(|| json::s(item, "onLimb"));
        let inherited = host
            .and_then(|h| {
                [suffix, "", "_L"]
                    .iter()
                    .find_map(|&side| self.hosts.get(&(h.into(), side.into())))
            })
            .copied()
            .unwrap_or(0);
        let shell = match item.get("surface") {
            None => inherited,
            Some(v) if v == "joined" => inherited,
            Some(v) if v == "continuous" => {
                self.continuous.insert(uid.into());
                inherited
            }
            Some(v) if v == "independent" || v == "separate" => {
                self.names.push(format!("{uid}{suffix}"));
                self.names.len()
            }
            Some(v) => return Err(Diagnostic::error("recipe.invalidField", uid, format!("/{list}/{index}/surface"),
                "surface must be joined, continuous, independent or separate", Some(v.clone()),
                serde_json::json!({"enum":["joined","continuous","independent","separate"]})).into()),
        };
        let key = (uid.into(), suffix.into());
        if let Some(previous) = self.previous.replace(key.clone()) {
            self.ranges.get_mut(&previous).unwrap().end = start;
        }
        self.ranges.insert(key, start..start);
        self.hosts.insert((uid.into(), suffix.into()), shell);
        self.starts.push((start, shell));
        Ok(())
    }

    /// End the open instance's range at `end`, before reading ranges.
    pub fn close(&mut self, end: usize) {
        if let Some(previous) = self.previous.take() {
            if let Some(r) = self.ranges.get_mut(&previous) { r.end = end; }
        }
    }

    /// Close the open instance and return the following primitives to the
    /// main clay field (shell 0), so clay laid out outside any instance (the
    /// joint trees') never inherits the last instance's separate shell.
    pub fn main_shell(&mut self, start: usize) {
        self.close(start);
        self.starts.push((start, 0));
    }

    pub fn remember(&mut self, uid: &str, suffix: &str, origin: V3, bone: &str) {
        self.mounts
            .insert((uid.into(), suffix.into()), (origin, bone.into()));
    }

    pub fn range(&self, uid: &str, suffix: &str) -> Option<Range<usize>> {
        self.ranges.get(&(uid.into(), suffix.into())).cloned()
    }

    pub fn mount(&self, uid: &str, suffix: &str) -> Option<&(V3, String)> {
        self.mounts.get(&(uid.into(), suffix.into()))
    }

    /// The instance (uid and side suffix) each primitive was generated for,
    /// where one was recorded.
    pub fn owners(&self, count: usize) -> Vec<Option<String>> {
        let mut out = vec![None; count];
        for ((uid, suffix), r) in &self.ranges {
            let end = if Some((uid.clone(), suffix.clone())) == self.previous { count } else { r.end.min(count) };
            for o in out.iter_mut().take(end).skip(r.start) { *o = Some(format!("{uid}{suffix}")); }
        }
        out
    }

    pub fn finish(self, count: usize) -> (HashSet<String>, Vec<usize>, Vec<String>) {
        let mut ids = Vec::new();
        if !self.names.is_empty() {
            let mut previous = 0;
            for (start, id) in self.starts {
                ids.resize(start, previous);
                previous = id;
            }
            ids.resize(count, previous);
        }
        (self.continuous, ids, self.names)
    }
}
