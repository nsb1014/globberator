//! Exact, standalone lookup of the parser-owned field facts. No recipe I/O.
use anyhow::{anyhow, bail, ensure, Context, Result};
use gb_core::field_fact::{FieldFact, FieldGroup};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Default)]
struct Registry {
    facts: BTreeMap<String, FieldFact>,
    children: BTreeMap<&'static str, BTreeMap<&'static str, FieldFact>>,
}

impl Registry {
    fn new(groups: impl IntoIterator<Item = FieldGroup>) -> Result<Self> {
        let mut out = Self::default();
        for group in groups {
            ensure!(!group.parent.is_empty(), "field group has no path");
            let children = out.children.entry(group.parent).or_default();
            for &fact in group.fields {
                ensure!(!fact.key.is_empty() && !fact.fact.trim().is_empty()
                    && !fact.fact.contains('\n') && !fact.fact.contains('\r'),
                    "{}.{} needs a single factual description", group.parent, fact.key);
                let path = format!("{}.{}", group.parent, fact.key);
                ensure!(!out.facts.contains_key(&path), "duplicate field lookup {path}");
                if let Some(example) = fact.example {
                    let _: Value = serde_json::from_str(example).with_context(|| format!("{path}: invalid field example JSON"))?;
                }
                out.facts.insert(path, fact);
                children.insert(fact.key, fact);
            }
        }
        for &parent in out.children.keys() {
            ensure!(!parent.contains('.') || out.facts.contains_key(parent), "no parent fact for {parent}");
        }
        Ok(out)
    }

    fn known(&self, path: &str) -> bool {
        self.facts.contains_key(path) || self.children.contains_key(path)
    }

    fn describe(&self, path: &str) -> Result<Value> {
        let fact = self.facts.get(path);
        let children = self.children.get(path);
        if fact.is_none() && children.is_none() {
            let suggestions = self.suggestions(path);
            bail!("no exact field lookup for {path:?}; try {}. Field lookup currently covers motion fields; other fields still have their existing descriptions.",
                suggestions.join(", "));
        }
        let mut value = json!({"field": path});
        if let Some(f) = fact {
            value["fact"] = json!(f.fact);
            if let Some(example) = f.example {
                value["example"] = serde_json::from_str(example).context("invalid field example")?;
            }
        }
        if let Some(children) = children {
            value["children"] = json!(children.values().map(|f| format!("{} — {}", f.key, f.fact)).collect::<Vec<_>>());
        }
        Ok(value)
    }

    /// A leaf name written without its required variant should name the
    /// exact variant paths, not choose one. Otherwise prefer real siblings;
    /// a typo in the parent itself uses the closest complete paths.
    fn suggestions(&self, path: &str) -> Vec<String> {
        if let Some((parent, key)) = path.rsplit_once('.') {
            let prefix = format!("{parent}.");
            let variants: Vec<_> = self.children.iter()
                .filter(|(group, fields)| group.starts_with(&prefix) && fields.contains_key(key))
                .map(|(group, _)| format!("{group}.{key}")).take(3).collect();
            if !variants.is_empty() { return variants; }
            if let Some(fields) = self.children.get(parent) {
                let mut siblings: Vec<_> = fields.keys().map(|k| (distance(key,k), format!("{parent}.{k}"))).collect();
                siblings.sort();
                if !siblings.is_empty() { return siblings.into_iter().take(3).map(|(_,p)|p).collect(); }
            }
        }
        let paths: BTreeSet<&str> = self.facts.keys().map(String::as_str).chain(self.children.keys().copied()).collect();
        let mut ranked: Vec<_> = paths.into_iter().map(|p| (distance(path,p),p)).collect();
        ranked.sort();
        ranked.into_iter().take(3).map(|(_,p)|p.to_owned()).collect()
    }
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<_> = b.chars().collect();
    let mut prior: Vec<usize> = (0..=b.len()).collect();
    let mut row = vec![0; b.len()+1];
    for (i, c) in a.chars().enumerate() {
        row[0] = i+1;
        for (j, &d) in b.iter().enumerate() {
            row[j+1] = (prior[j+1]+1).min(row[j]+1).min(prior[j]+(c!=d) as usize);
        }
        std::mem::swap(&mut prior, &mut row);
    }
    prior[b.len()]
}

fn registry() -> Result<&'static Registry> {
    static REGISTRY: OnceLock<Result<Registry,String>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut groups = gb_rig::params::motion_field_groups();
        groups.extend(gb_motion::field_groups());
        Registry::new(groups).map_err(|e| format!("{e:#}"))
    }).as_ref().map_err(|e| anyhow!("field lookup: {e}"))
}

pub(crate) fn known(path: &str) -> Result<bool> { Ok(registry()?.known(path)) }

pub(crate) fn describe(path: &str) -> Result<Value> {
    ensure!(!path.is_empty() && path.len() <= 256 && !path.chars().any(char::is_whitespace),
        "describe --field needs one exact path (up to 256 characters), e.g. motion.clips.rootMotion");
    registry()?.describe(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parser_owned_groups_are_unique_and_every_exact_path_resolves() {
        let r = registry().unwrap();
        assert!(r.known("motion"));
        for (path, fact) in &r.facts {
            let result = r.describe(path).unwrap();
            assert_eq!(result["field"], *path);
            assert_eq!(result["fact"], fact.fact);
            if fact.example.is_some() { assert!(result.get("example").is_some(), "{path}"); }
        }
        for (path, children) in &r.children {
            let result = r.describe(path).unwrap();
            assert_eq!(result["children"].as_array().unwrap().len(), children.len(), "{path}");
            // Published child rows are single lines, and the same key can
            // always be looked up without knowing a recipe or map name.
            for key in children.keys() {
                assert!(r.known(&format!("{path}.{key}")));
            }
        }
        for path in ["motion.clips.supportSchedule","motion.clips.style","motion.clips.overlay","motion.wholeBody","motion.walkSpeed"] {
            assert!(!r.known(path),"{path}");
        }
        assert!(r.known("motion.trunkFlexibility"));
        assert!(r.known("motion.clips.rootMotion"));
        assert!(r.known("motion.clips.ops.hold.at"));
        assert!(r.known("motion.clips.tracks.bone:NAME.rotation.keys"));
    }

    #[test]
    fn wrong_paths_suggest_known_variants_or_siblings_without_selecting() {
        let r=registry().unwrap();
        let missing=r.describe("motion.clips.ops.at").unwrap_err().to_string();
        for p in ["motion.clips.ops.hold.at","motion.clips.ops.plant.at","motion.clips.ops.release.at"] {
            assert!(missing.contains(p),"{missing}");
        }
        let typo=r.describe("motion.clips.ops.hold.gpa").unwrap_err().to_string();
        assert!(typo.contains("motion.clips.ops.hold.gap"),"{typo}");
        let literal=r.describe("motion.clips.tracks.bone:NAME.rotation.keys").unwrap();
        assert!(literal["fact"].is_string());
        let hold=r.describe("motion.clips.ops.hold").unwrap();
        assert!(hold["fact"].is_string() && hold["children"].as_array().unwrap().iter()
            .any(|v|v.as_str().unwrap().starts_with("at — ")));
        assert!(describe("").is_err() && describe(&"a".repeat(257)).is_err());
    }

    #[test]
    fn bad_registry_data_cannot_silently_override_a_fact() {
        static A: &[FieldFact] = &[FieldFact::new("x","number")];
        static B: &[FieldFact] = &[FieldFact::new("x","string")];
        static BAD: &[FieldFact] = &[FieldFact::with_example("y","number","not JSON")];
        assert!(Registry::new([FieldGroup::new("test",A),FieldGroup::new("test",B)]).is_err());
        assert!(Registry::new([FieldGroup::new("test",BAD)]).is_err());
    }
}
