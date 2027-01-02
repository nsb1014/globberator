//! Exact, standalone lookup of the parser-owned field facts. No recipe I/O.
use anyhow::{anyhow, ensure, Context, Result};
use gb_core::field_fact::{FieldAlias, FieldFact, FieldGroup};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Default)]
struct Registry {
    facts: BTreeMap<String, FieldFact>,
    children: BTreeMap<&'static str, BTreeMap<&'static str, FieldFact>>,
    aliases: BTreeMap<&'static str, &'static str>,
    rows: BTreeMap<&'static str, u8>,
    optional_rows: BTreeSet<&'static str>,
    maps: BTreeSet<&'static str>,
    variants: BTreeMap<&'static str, BTreeSet<&'static str>>,
}

fn field_path(parent: &str, key: &str) -> String {
    if parent.is_empty() { key.to_owned() } else { format!("{parent}.{key}") }
}

// Written paths carry actual object keys and explicit array brackets. Keep
// pointer keys whole (track names often contain a literal dot); do not turn
// malformed paths or numbers in arbitrary objects into valid lookups.
struct Word {
    text: String,
    bracket: bool,
}

impl Word {
    fn key(&self) -> Option<&str> { (!self.bracket).then_some(self.text.as_str()) }
    fn index(&self) -> bool {
        !self.text.is_empty() && self.text.bytes().all(|b| b.is_ascii_digit())
    }
}

fn written_words(path: &str) -> Option<(bool, Vec<Word>)> {
    let mut words = Vec::new();
    if let Some(pointer) = path.strip_prefix('/') {
        for token in pointer.split('/') {
            let mut text = String::new();
            let mut chars = token.chars();
            while let Some(c) = chars.next() {
                text.push(if c == '~' {
                    match chars.next()? { '0' => '~', '1' => '/', _ => return None }
                } else { c });
            }
            if text.is_empty() { return None; }
            words.push(Word { text, bracket: false });
        }
        return Some((true, words));
    }
    let mut rest = path;
    loop {
        let end = rest.find(['.', '[', ']', '/']).unwrap_or(rest.len());
        if end == 0 { return None; }
        words.push(Word { text: rest[..end].to_owned(), bracket: false });
        rest = &rest[end..];
        while let Some(after) = rest.strip_prefix('[') {
            let (index, next) = after.split_once(']')?;
            if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) { return None; }
            words.push(Word { text: index.to_owned(), bracket: true });
            rest = next;
        }
        if rest.is_empty() { return Some((false, words)); }
        rest = rest.strip_prefix('.')?;
    }
}

// Only registered template names stand for author-chosen keys. A channel's
// literal suffix and selector prefix must match; neither is fuzzy.
fn selector_head(template: &str, word: &str) -> bool {
    if template == word { return true; }
    match template {
        "NAME" | "UID" => !word.is_empty(),
        "LIMB" => !word.is_empty() && !word.contains(':'),
        _ => {
            let Some((prefix, name)) = template.split_once(':') else { return false; };
            let Some((actual, value)) = word.split_once(':') else { return false; };
            matches!(name, "NAME" | "UID" | "LIMB") && prefix == actual && !value.is_empty()
        }
    }
}

fn selector_matches(template: &str, word: &str) -> bool {
    if template == word { return true; }
    if let Some((head, tail)) = template.rsplit_once('.') {
        return word.rsplit_once('.').is_some_and(|(actual, suffix)| {
            suffix == tail && selector_head(head, actual)
        });
    }
    selector_head(template, word)
}

// These are actual named maps and row arrays, not arbitrary suffixes.
// Their children describe the map value or an array row without its index.
// Numeric values inside e.g. rootMotion or track key rows are not field names.
fn named_map(path: &str) -> bool {
    matches!(path, "motion.clips" | "motion.drivers" | "motion.clips.scene.objects")
}

fn row_array(path: &str) -> bool {
    matches!(path, "motion.clips.ops" | "motion.clips.scene.objects.keys"
        | "motion.clips.scene.probes" | "motion.drivers.moves.pose:LIMB"
        | "motion.corrections" | "motion.touches")
}

enum Written {
    Known(String),
    Missing { at: String, tail: String },
    Ambiguous(Vec<String>),
}

impl Registry {
    #[cfg(test)]
    fn new(groups: impl IntoIterator<Item = FieldGroup>) -> Result<Self> {
        Self::with_aliases(groups, std::iter::empty())
    }

    fn with_aliases(groups: impl IntoIterator<Item = FieldGroup>,
        aliases: impl IntoIterator<Item = FieldAlias>) -> Result<Self> {
        let mut out = Self::default();
        for group in groups {
            ensure!(!group.parent.starts_with('.') && !group.parent.ends_with('.'),
                "invalid field group path {:?}", group.parent);
            if group.rows > 0 {
                ensure!(group.rows <= 4, "invalid array depth at {}", group.parent);
                if let Some(previous) = out.rows.insert(group.parent, group.rows) {
                    ensure!(previous == group.rows, "conflicting array depths at {}", group.parent);
                }
            }
            if group.optional_rows { out.optional_rows.insert(group.parent); }
            if group.named { out.maps.insert(group.parent); }
            let children = out.children.entry(group.parent).or_default();
            for &fact in group.fields {
                let path = field_path(group.parent, fact.key);
                ensure!(!fact.key.is_empty() && !fact.fact.trim().is_empty()
                    && !fact.fact.contains('\n') && !fact.fact.contains('\r'),
                    "{path} needs a single factual description");
                ensure!(!out.facts.contains_key(&path), "duplicate field lookup {path}");
                if let Some(example) = fact.example {
                    let _: Value = serde_json::from_str(example).with_context(|| format!("{path}: invalid field example JSON"))?;
                }
                if group.variants { out.variants.entry(group.parent).or_default().insert(fact.key); }
                out.facts.insert(path, fact);
                children.insert(fact.key, fact);
            }
        }
        let root = out.children.contains_key("");
        for &parent in out.children.keys() {
            ensure!(parent.is_empty() || (!root && !parent.contains('.')) || out.facts.contains_key(parent),
                "no parent fact for {parent}");
        }
        for alias in aliases {
            ensure!(out.facts.contains_key(alias.path), "no source fact for alias {}", alias.path);
            ensure!(!out.children.contains_key(alias.path), "alias {} also declares children", alias.path);
            ensure!(!alias.target.is_empty() && out.children.contains_key(alias.target),
                "alias {} has no canonical group {}", alias.path, alias.target);
            ensure!(out.aliases.insert(alias.path, alias.target).is_none(), "duplicate field alias {}", alias.path);
            if alias.rows > 0 {
                ensure!(alias.rows <= 4, "invalid array depth at {}", alias.path);
                out.rows.insert(alias.path, alias.rows);
            }
            if alias.optional_rows { out.optional_rows.insert(alias.path); }
            if alias.named { out.maps.insert(alias.path); }
        }
        ensure!(out.rows.keys().all(|p| !out.maps.contains(p)), "field container cannot be both a row array and named map");
        Ok(out)
    }

    fn schema_at<'a>(&self, path: &'a str) -> &'a str {
        self.aliases.get(path).copied().unwrap_or(path)
    }

    fn row_depth(&self, path: &str) -> u8 {
        self.rows.get(path).copied().unwrap_or_else(|| u8::from(row_array(path)))
    }
    fn is_named(&self, path: &str) -> bool { named_map(path) || self.maps.contains(path) }

    fn known(&self, path: &str) -> bool {
        self.facts.contains_key(path) || self.children.contains_key(path)
    }

    // Match a whole literal child key. In a pointer it is one token; in a
    // dotted path a channel may occupy two words. Prefer the longest actual
    // key and exact over template at equal length; refuse competing templates.
    fn next(&self, at: &str, words: &[Word], pointer: bool) -> Option<(String, usize)> {
        let at = self.schema_at(at);
        let mut candidates = Vec::new();
        for &key in self.children.get(at)?.keys() {
            let count = if pointer { 1 } else { key.split('.').count() };
            let Some(slice) = words.get(..count) else { continue; };
            let Some(parts) = slice.iter().map(Word::key).collect::<Option<Vec<_>>>() else { continue; };
            let text = parts.join(".");
            if selector_matches(key, &text) {
                candidates.push((count, key == text, key));
            }
        }
        candidates.sort_unstable_by(|a, b| b.cmp(a));
        let &(count, exact, key) = candidates.first()?;
        if candidates.get(1).is_some_and(|other| (other.0, other.1) == (count, exact)) {
            return None;
        }
        Some((field_path(at, key), count))
    }

    /// Normalize a recipe or diagnostic path to the registered schema path.
    /// No recipe is read: only omit names/indices at known containers, and
    /// only omit a name when an actual value field follows it. The complete
    /// direct traversal wins. A clip or object can also be named after a
    /// schema child (e.g. a clip called "length"); only if direct traversal
    /// fails, try the recorded map-entry alternatives and require one exact
    /// registered field, never a guessed or merely partial match.
    fn written(&self, path: &str) -> Option<Written> {
        let (pointer, words) = written_words(path)?;
        let at = words.first()?.key()?.to_owned();
        if !self.known(&at) { return None; }
        let mut alternatives = Vec::new();
        let direct = self.walk_written(&words, pointer, at, 1, &mut alternatives);
        if matches!(&direct, Some(Written::Known(_))) { return direct; }
        let mut seen = BTreeSet::new();
        let mut resolved = BTreeSet::new();
        while let Some((at, i)) = alternatives.pop() {
            if !seen.insert((at.clone(), i)) { continue; }
            if let Some(Written::Known(path)) = self.walk_written(&words, pointer, at, i, &mut alternatives) {
                if self.facts.contains_key(&path) { resolved.insert(path); }
            }
        }
        match resolved.len() {
            0 => direct,
            1 => Some(Written::Known(resolved.into_iter().next().unwrap())),
            _ => Some(Written::Ambiguous(resolved.into_iter().collect())),
        }
    }

    fn walk_written(&self, words: &[Word], pointer: bool, mut at: String, mut i: usize,
        alternatives: &mut Vec<(String, usize)>) -> Option<Written> {
        while i < words.len() {
            let depth = self.row_depth(&at);
            if depth > 0 {
                if words[i].index() {
                    for _ in 0..depth {
                        if !words.get(i).is_some_and(Word::index) { return None; }
                        i += 1;
                    }
                    if i == words.len() { break; }
                } else if pointer && !self.optional_rows.contains(at.as_str()) {
                    return None;
                }
            }
            let through_name = || {
                if self.is_named(&at) && words[i].key().is_some() && i+1 < words.len() {
                    self.next(&at, &words[i+1..], pointer).map(|(key, n)| (key, n+1))
                } else { None }
            };
            // In a JSON Pointer a named map entry is a real key, even when
            // it happens to be named "copy" or "shape". On a dot path prefer
            // the direct child; remember a competing map-entry interpretation
            // for the case where the full direct path cannot be resolved.
            // A concrete diagnostic path lacks the discriminator value.
            // Explore only parser-declared variant children, and only after
            // the complete ordinary path fails. The common/direct fact wins.
            let schema = self.schema_at(&at);
            if words[i].key().is_some() {
                if let Some(kinds) = self.variants.get(schema) {
                    for &kind in kinds {
                        let variant = field_path(schema, kind);
                        if self.children.contains_key(self.schema_at(&variant)) {
                            alternatives.push((variant, i));
                        }
                    }
                }
            }
            let found = if pointer && self.is_named(&at) {
                through_name()
            } else {
                match (self.next(&at, &words[i..], pointer), through_name()) {
                    (Some(direct), Some((name, count))) => {
                        alternatives.push((name, i+count));
                        Some(direct)
                    }
                    (direct, other) => direct.or(other),
                }
            };
            match found {
                Some((key, count)) => { at = key; i += count; }
                // A pointer to a number inside a plain value, such as /limbs/0/segments/1/2:
                // the field that holds it is the one to look up.
                None if pointer && words[i..].iter().all(Word::index) && self.facts.contains_key(&at)
                    && !self.children.contains_key(schema) && depth == 0 => return Some(Written::Known(at)),
                None => {
                    let tail = words[i..].iter().map(Word::key).collect::<Option<Vec<_>>>()?.join(".");
                    return Some(Written::Missing { at, tail });
                }
            }
        }
        self.known(&at).then_some(Written::Known(at))
    }

    fn required_op_kind(&self, at: &str, tail: &str) -> Option<(Vec<&str>, Vec<String>)> {
        if at != "motion.clips.ops" { return None; }
        let mut kinds = Vec::new();
        let mut paths = Vec::new();
        for &kind in self.children.get("motion.clips.ops.op")?.keys() {
            let path = format!("{at}.{kind}.{tail}");
            if self.known(&path) {
                kinds.push(kind);
                paths.push(path);
            }
        }
        (!kinds.is_empty()).then_some((kinds, paths))
    }

    fn describe(&self, path: &str) -> Result<Value> {
        let written = if self.known(path) { None } else { self.written(path) };
        if let Some(Written::Ambiguous(paths)) = &written {
            return Err(gb_core::diagnostic::Diagnostic::error("field.ambiguous","describe","--field",format!("no exact field lookup for {path:?}; ambiguous written path; use one exact field path: {}.",paths.join(", ")),Some(json!(path)),json!({"enum":paths})).into());
        }
        let canonical = match &written {
            Some(Written::Known(at)) => at.as_str(),
            _ => path,
        };
        let fact = self.facts.get(canonical);
        let children = self.children.get(self.schema_at(canonical));
        if fact.is_none() && children.is_none() {
            let mut tried = path.to_owned();
            if let Some(Written::Missing { at, tail }) = &written {
                if let Some((kinds, paths)) = self.required_op_kind(at, tail) {
                    return Err(gb_core::diagnostic::Diagnostic::error("field.missingKind","describe","--field",format!("no exact field lookup for {path:?}; put the op's kind after ops: {at}.KIND.{tail}, where KIND is {}; try {}.",kinds.join(", "),paths.join(", ")),Some(json!(path)),json!({"enum":paths,"kind":kinds,"pattern":format!("{at}.KIND.{tail}")})).into());
                }
                tried = format!("{at}.{tail}");
            }
            let suggestions = self.suggestions(&tried);
            let hint = if suggestions.is_empty() { String::new() }
                else { format!("; try {}", suggestions.join(", ")) };
            return Err(gb_core::diagnostic::Diagnostic::error("field.unknown","describe","--field",format!("no exact field lookup for {path:?}{hint}. Other descriptions remain available through describe --part and help."),Some(json!(path)),json!({"type":"string","format":"known-field-path","suggestions":suggestions})).into());
        }
        let mut value = json!({"field": canonical});
        if let Some(f) = fact {
            value["fact"] = json!(f.fact);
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
            let parent = self.schema_at(parent);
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
        let paths: BTreeSet<&str> = self.facts.keys().map(String::as_str).chain(self.children.keys().copied()).filter(|p| !p.is_empty()).collect();
        let suffix = format!(".{path}");
        let mut ends: Vec<_> = paths.iter().filter(|p| p.ends_with(&suffix)).copied().collect();
        if !ends.is_empty() {
            ends.sort_by_key(|p| (p.len(), *p));
            return ends.into_iter().take(3).map(str::to_owned).collect();
        }
        // A short exact suffix may give a useful suggestion, but unrelated
        // recipe roots have no migrated facts yet. Do not rank motion fields
        // just because they happen to share a few letters.
        let first = path.split('.').next().unwrap_or("");
        if !self.known(first) {
            // One mistyped root key can suggest actual root siblings, not
            // unrelated deep fields. An unknown external path stays unknown.
            if !path.contains('.') && !path.starts_with('/') {
                if let Some(root) = self.children.get("") {
                    let mut roots: Vec<_> = root.keys().map(|k| (distance(path, k), *k))
                        .filter(|(n,_)| *n <= 2).collect();
                    roots.sort_unstable();
                    return roots.into_iter().take(3).map(|(_,k)| k.to_owned()).collect();
                }
            }
            return Vec::new();
        }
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
        let mut groups = gb_core::recipe::root_field_groups();
        groups.extend(gb_core::recipe::structural_field_groups());
        groups.extend(gb_core::joint_intent::field_groups());
        groups.extend(gb_parts::field_groups());
        groups.extend(gb_rig::structural_field_groups());
        groups.extend(gb_rig::params::motion_field_groups());
        groups.extend(gb_motion::field_groups());
        groups.extend(crate::anatomy::field_groups());
        groups.extend(crate::deformations::field_groups());
        groups.extend(crate::updates::field_groups());
        let mut aliases=gb_core::recipe::structural_field_aliases();
        aliases.extend(gb_parts::field_aliases());
        aliases.extend(gb_rig::structural_field_aliases());
        Registry::with_aliases(groups, aliases).map_err(|e| format!("{e:#}"))
    }).as_ref().map_err(|e| anyhow!("field lookup: {e}"))
}

pub(crate) fn canonical(path: &str) -> Result<Option<String>> {
    if path.is_empty() || path.len() > 256 || path.chars().any(char::is_whitespace) { return Ok(None); }
    let r=registry()?;
    if r.known(path) { return Ok(Some(path.to_owned())); }
    Ok(match r.written(path) { Some(Written::Known(at)) => Some(at), _ => None })
}


pub(crate) fn describe(path: &str) -> Result<Value> {
    if path.is_empty() || path.len()>256 || path.chars().any(char::is_whitespace) {
        return Err(gb_core::diagnostic::Diagnostic::error("field.invalidPath","describe","--field","expected one exact field path",Some(json!(path)),json!({"type":"string","minLength":1,"maxLength":256,"pattern":"^\\S+$"})).into());
    }
    registry()?.describe(path)
}

/// A generator card's bounded subset of parser-owned facts. Each exact path
/// occurs once; shared field schemas are referenced by their real alias and
/// expanded once under their canonical path. No example values are emitted.
pub(crate) fn generator_facts(roots: &[(&str, bool)]) -> Result<Value> {
    fn add(r: &Registry, path: &str, deep: bool, facts: &mut BTreeMap<String, String>,
        aliases: &mut BTreeMap<String, String>, expanded: &mut BTreeSet<String>) -> Result<()> {
        let fact = r.facts.get(path).with_context(|| format!("unknown generator field {path}"))?;
        facts.entry(path.to_owned()).or_insert_with(|| fact.fact.to_owned());
        let schema = r.schema_at(path);
        if path != schema {
            aliases.insert(path.to_owned(), schema.to_owned());
        }
        let Some(children) = r.children.get(schema) else { return Ok(()); };
        if deep && !expanded.insert(schema.to_owned()) { return Ok(()); }
        for child in children.values() {
            let child_path = field_path(schema, child.key);
            facts.entry(child_path.clone()).or_insert_with(|| child.fact.to_owned());
            if deep {
                add(r, &child_path, true, facts, aliases, expanded)?;
            }
        }
        Ok(())
    }

    let r = registry()?;
    let (mut facts, mut aliases, mut expanded) = (BTreeMap::new(), BTreeMap::new(), BTreeSet::new());
    for &(path, deep) in roots { add(r, path, deep, &mut facts, &mut aliases, &mut expanded)?; }
    Ok(json!({"facts": facts, "aliases": aliases}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generator_cards_expand_exact_relevant_parser_facts_without_examples() {
        for (id, needed) in [
            ("prims", &["parts.params.prims.shapes.cone.r", "parts.params.prims.hinges", "parts.mount.frame", "parts.mount.depth"][..]),
            ("chain", &["limbs.sections", "limbs.tip.params.prims.hinges", "limbs.articulation", "limbs.articulation.each", "limbs.mount.frame", "limbs.mount.depth"][..]),
        ] {
            let card = crate::ops::describe_part(id).unwrap();
            let facts = card["fieldFacts"]["facts"].as_object().unwrap();
            assert!(facts.len() < 300, "{id}: {} unrelated facts", facts.len());
            for path in needed { assert!(facts.contains_key(*path), "{id} lacks {path}"); }
            if id == "chain" {
                assert!(!facts.contains_key("parts.params.prims.shapes.cone.r"));
                assert!(card["shapes"].as_str().unwrap().contains("describe --part prims"));
            }
            for (path, fact) in facts {
                assert_eq!(*fact, describe(path).unwrap()["fact"], "{id}: {path}");
                assert!(fact.is_string() && !path.starts_with("motion."), "{id}: {path}");
            }
            for (path, target) in card["fieldFacts"]["aliases"].as_object().unwrap() {
                let target = target.as_str().unwrap();
                assert_eq!(registry().unwrap().schema_at(path), target, "{path}");
                assert!(facts.contains_key(path), "{path}");
            }
        }
    }

    #[test]
    fn parser_owned_groups_are_unique_and_every_exact_path_resolves() {
        let r = registry().unwrap();
        assert!(r.known("motion"));
        let root = &r.children[""];
        assert_eq!(root.len(), gb_core::recipe::TOP_LEVEL_KEYS.len());
        for key in gb_core::recipe::TOP_LEVEL_KEYS {
            assert!(root.contains_key(key), "{key}");
        }
        assert_eq!(r.describe("/format").unwrap()["field"], "format");
        assert!(!r.known(".format"));
        for (path, fact) in &r.facts {
            let result = r.describe(path).unwrap();
            assert_eq!(result["field"], *path);
            assert_eq!(result["fact"], fact.fact);
            assert!(result.get("example").is_none(), "{path}: internal examples must not be displayed");
        }
        for (path, children) in &r.children {
            let result = r.describe(path).unwrap();
            assert_eq!(result["children"].as_array().unwrap().len(), children.len(), "{path}");
            // Published child rows are single lines, and the same key can
            // always be looked up without knowing a recipe or map name.
            for key in children.keys() {
                assert!(r.known(&field_path(path, key)));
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
        let missing=r.describe("motion.clips.ops.at").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        for p in ["motion.clips.ops.hold.at","motion.clips.ops.plant.at","motion.clips.ops.release.at"] {
            assert!(missing.allowed["enum"].as_array().unwrap().contains(&json!(p)),"{missing:?}");
        }
        let typo=r.describe("motion.clips.ops.hold.gpa").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(typo.code,"field.unknown");assert!(typo.allowed["suggestions"].as_array().unwrap().contains(&json!("motion.clips.ops.hold.gap")));
        let literal=r.describe("motion.clips.tracks.bone:NAME.rotation.keys").unwrap();
        assert!(literal["fact"].is_string());
        let hold=r.describe("motion.clips.ops.hold").unwrap();
        assert!(hold["fact"].is_string() && hold["children"].as_array().unwrap().iter()
            .any(|v|v.as_str().unwrap().starts_with("at — ")));
        assert!(describe("").is_err() && describe(&"a".repeat(257)).is_err());
    }

    #[test]
    fn written_paths_resolve_exactly_at_schema_containers() {
        let r=registry().unwrap();
        for (written, expected) in [
            ("motion.clips.walk.rootMotion", "motion.clips.rootMotion"),
            ("/motion/clips/a/scene/objects/rock/keys/0/time", "motion.clips.scene.objects.keys.time"),
            ("motion.clips.walk.tracks.bone:core.rotation", "motion.clips.tracks.bone:NAME.rotation"),
            ("motion.clips.walk.scene.objects.rock.keys[0].time", "motion.clips.scene.objects.keys.time"),
            ("motion.clips.walk.scene.probes[2].joint", "motion.clips.scene.probes.joint"),
            ("motion.clips.walk.tracks.fore_L.hand", "motion.clips.tracks.LIMB.hand"),
            ("motion.drivers.tail.moves.row:tail.rotation.first", "motion.drivers.moves.row:UID.rotation.first"),
            ("/motion/drivers/my~1driver/moves/pose:fore_L/0/aim", "motion.drivers.moves.pose:LIMB.aim"),
            ("/motion/clips/a/tracks/shape:face.with.dots/keys", "motion.clips.tracks.shape:NAME.keys"),
            ("/motion/clips/a/tracks/bone:neck.part.rotation/keys", "motion.clips.tracks.bone:NAME.rotation.keys"),
            ("/motion/clips/copy/speed", "motion.clips.speed"),
            ("motion.clips.copy.speed", "motion.clips.copy.speed"),
            ("motion.clips.length.rootMotion", "motion.clips.rootMotion"),
            ("motion.clips.copy.rootMotion", "motion.clips.rootMotion"),
            ("motion.clips.copy.scene.objects.shape.keys[0].time", "motion.clips.scene.objects.keys.time"),
            ("motion.clips.0.rootMotion", "motion.clips.rootMotion"),
            ("motion.clips.sway.ops[0].ease", "motion.clips.ops.ease"),
            ("motion.clips.a.drift.bone:tail.rotation.by", "motion.clips.drift.bone:NAME.rotation.by"),
            ("/motion/clips/a/drift/fore_L.hand/every", "motion.clips.drift.LIMB.hand.every"),
            ("motion.corrections[0].bones.tail", "motion.corrections.bones.NAME"),
            ("/motion/corrections/0/bones/neck~1tail", "motion.corrections.bones.NAME"),
            ("motion.touches[1].depth", "motion.touches.depth"),
            ("/motion/dynamics/tail/freq", "motion.dynamics.tail.freq"),
        ] {
            assert_eq!(r.describe(written).unwrap_or_else(|e| panic!("{written}: {e}")),
                r.describe(expected).unwrap(), "{written}");
        }
    }

    #[test]
    fn written_paths_do_not_guess_a_missing_kind_or_repair_typos() {
        let r=registry().unwrap();
        let op=r.describe("motion.clips.sway.ops[0].limb").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(op.code,"field.missingKind");assert_eq!(op.allowed["pattern"],"motion.clips.ops.KIND.limb");
        for &kind in r.children["motion.clips.ops.op"].keys() {
            let p=format!("motion.clips.ops.{kind}.limb");
            assert_eq!(op.allowed["enum"].as_array().unwrap().contains(&json!(p)),r.known(&p),"{kind}: {op:?}");
        }
        let short=r.describe("hold.at").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert!(short.allowed["suggestions"].as_array().unwrap().contains(&json!("motion.clips.ops.hold.at")));
        let typo=r.describe("motion.clips.rootMoton").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert!(typo.allowed["suggestions"].as_array().unwrap().contains(&json!("motion.clips.rootMotion")));
        let outside=r.describe("unmigrated.radii").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(r.describe("limbs.radii").unwrap()["field"], "limbs.radii");
        assert_eq!(outside.allowed["suggestions"],json!([]));
        for invalid in [
            "motion.0.clips.rootMotion",
            "motion.clips[0].rootMotion",
            "motion.clips.walk.0.rootMotion",
            "motion.clips..rootMotion",
            "motion.clips.walk.rootMotion[0].length",
            "motion.clips.walk.scene.objects.rock.keys[0][1].time",
            "motion.clips.walk.tracks.bone:core.rotaton",
            "motion.clips.walk.tracks.bone:core.rotation[0].keys",
            "motion.clips.walk.tracks.bone:.rotation",
            "motion.clips.copy.walk.speed",
            "motion.clips.copy.rootMotion[0]",
            "motion.clips.length.rootMotion.0",
            "motion.clips.copy.scene.objects.extra.shape.keys[0].time",
            "/motion/clips/a/scene/objects/rock/keys/time",
            "/motion/clips/a/scene/objects/rock/keys/notANumber/time",
            "/motion/clips/a/scene/objects/rock/keys/0/1/time",
            "/motion/clips/a~2b/rootMotion",
            "/motion/clips/rootMoton",
        ] {
            assert!(r.describe(invalid).is_err(), "unexpected resolution: {invalid}");
        }
    }

    #[test]
    fn conflicting_map_name_fallbacks_are_not_selected() {
        // Deliberately construct two possible interpretations using only
        // actual registered children, both of which could finish once a
        // direct dot traversal has failed.
        const ROOT: &[FieldFact] = &[FieldFact::new("clips","map")];
        const CLIPS: &[FieldFact] = &[FieldFact::new("scene","object"),FieldFact::new("objects","object")];
        const OBJS: &[FieldFact] = &[FieldFact::new("objects","map")];
        const SHAPES: &[FieldFact] = &[FieldFact::new("shape","object"),FieldFact::new("keys","array")];
        const SHAPE: &[FieldFact] = &[FieldFact::new("shape","object")];
        const KEYS: &[FieldFact] = &[FieldFact::new("keys","array")];
        let r=Registry::new([
            FieldGroup::new("motion",ROOT), FieldGroup::new("motion.clips",CLIPS),
            FieldGroup::new("motion.clips.scene",OBJS), FieldGroup::new("motion.clips.scene.objects",SHAPES),
            FieldGroup::new("motion.clips.objects",SHAPE), FieldGroup::new("motion.clips.objects.shape",KEYS),
        ]).unwrap();
        let e=r.describe("motion.clips.scene.objects.shape.keys").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(e.code,"field.ambiguous");
        for p in ["motion.clips.scene.objects.keys","motion.clips.objects.shape.keys"] {
            assert!(e.allowed["enum"].as_array().unwrap().contains(&json!(p)),"{e:?}");
        }
    }

    #[test]
    fn shared_aliases_keep_actual_context_and_follow_recursive_children() {
        const ROOT: &[FieldFact] = &[FieldFact::new("a","object")];
        const A: &[FieldFact] = &[FieldFact::new("mask","object"),FieldFact::new("alias","rows"),FieldFact::new("rails","nested rows"),FieldFact::new("maybe","object or rows")];
        const MASK: &[FieldFact] = &[FieldFact::new("name","string"),FieldFact::new("union","rows")];
        let r=Registry::with_aliases([
            FieldGroup::new("",ROOT), FieldGroup::new("a",A), FieldGroup::new("a.mask",MASK)
        ],[
            FieldAlias::new("a.alias","a.mask").rows(),
            FieldAlias::new("a.mask.union","a.mask").rows(),
            FieldAlias::new("a.rails","a.mask").row_depth(2),
            FieldAlias::new("a.maybe","a.mask").optional_rows(),
        ]).unwrap();
        assert_eq!(r.describe("a.alias").unwrap()["fact"], "rows");
        assert_eq!(r.describe("a.alias").unwrap()["children"].as_array().unwrap().len(), 2);
        for path in ["/a/alias/0/union/1/name","a.alias[0].union[1].name","a.alias.union.name",
            "/a/rails/0/1/name","a.rails[0][1].name","a.rails.name","/a/maybe/name","/a/maybe/0/name"] {
            assert_eq!(r.describe(path).unwrap()["field"], "a.mask.name", "{path}");
        }
        for path in ["/a/alias/name","a.mask[0].name","a.alias[0][1].name","/a/rails/0/name","a.rails[0][1][2].name","/a/maybe/0/1/name"] {
            assert!(r.describe(path).is_err(), "{path}");
        }
        assert!(Registry::with_aliases([FieldGroup::new("a",A)],
            [FieldAlias::new("a.alias","a.missing")]).is_err());
    }

    #[test]
    fn omitted_variant_resolves_only_one_exact_registered_field() {
        const ROOT: &[FieldFact] = &[FieldFact::new("a","object")];
        const A: &[FieldFact] = &[FieldFact::new("items","rows")];
        const COMMON: &[FieldFact] = &[FieldFact::new("type","selector")];
        const VARIANTS: &[FieldFact] = &[FieldFact::new("one","variant"),FieldFact::new("two","variant")];
        const ONE: &[FieldFact] = &[FieldFact::new("radius","number"),FieldFact::new("height","number")];
        const TWO: &[FieldFact] = &[FieldFact::new("radius","number")];
        let r=Registry::new([
            FieldGroup::new("",ROOT), FieldGroup::new("a",A),
            FieldGroup::new("a.items",COMMON).rows(), FieldGroup::new("a.items",VARIANTS).variants(),
            FieldGroup::new("a.items.one",ONE), FieldGroup::new("a.items.two",TWO),
        ]).unwrap();
        assert_eq!(r.describe("/a/items/0/height").unwrap()["field"], "a.items.one.height");
        assert_eq!(r.describe("a.items.two.radius").unwrap()["field"], "a.items.two.radius");
        let e=r.describe("/a/items/0/radius").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        assert_eq!(e.code,"field.ambiguous");assert_eq!(e.allowed["enum"],json!(["a.items.one.radius","a.items.two.radius"]));
        assert!(r.describe("/a/items/0/1/height").is_err());
        assert!(r.describe("a.items.unknown").is_err());
    }

    #[test]
    fn numeric_pointer_tails_resolve_the_containing_plain_field() {
        let r=registry().unwrap();
        for (path, field) in [
            ("/limbs/0/segments/1/2", "limbs.segments"),
            ("/limbs/2/radii/0", "limbs.radii"),
            ("/motion/clips/walk/rootMotion/0/2", "motion.clips.rootMotion"),
        ] {
            assert_eq!(r.describe(path).unwrap(), r.describe(field).unwrap(), "{path}");
        }
        for path in ["limbs[0].segments[1][2]", "limbs.0.segments.1.2",
            "/limbs/0/segments/1/length", "/motion/clips/walk/ops/0/1",
            "/motion/clips/walk/scene/objects/rock/keys/0/1"] {
            assert!(r.describe(path).is_err(), "{path}");
        }
    }

    #[test]
    fn actual_structural_paths_keep_variant_and_alias_context() {
        let r=registry().unwrap();
        for (written, exact) in [
            ("limbs[2].radii","limbs.radii"),
            ("/limbs/2/connect/mode","limbs.connect.mode"),
            ("/parts/0/connect/1/gap","limbs.connect.gap"),
            ("/parts/0/params/shapes/2/rings","parts.params.prims.shapes.loft.rings"),
            ("/parts/0/params/shapes/2/mesh/vertices","parts.params.prims.shapes.mesh.mesh.vertices"),
            ("/parts/0/params/rails/0/1/from/joint","parts.params.volume.anchors.joint"),
            ("/rig/constraints/knee/axis","rig.constraints.NAME.axis"),
            ("sculpt.ops[0].mask.union[0].invert.sphere","sculpt.ops.mask.sphere"),
            ("material.shell.mask.union[0].sphere","sculpt.ops.mask.sphere"),
        ] {
            assert_eq!(r.describe(written).unwrap_or_else(|e|panic!("{written}: {e}"))["field"], exact, "{written}");
        }
        for field in ["sculpt.ops.pinch","shapes.ops.pinch"] {
            let v=r.describe(field).unwrap();
            assert!(v["fact"].as_str().unwrap().contains("Crease/ridge"), "{field}: {v}");
            assert!(v.get("children").is_none(), "{field}: {v}");
        }
        for field in ["sculpt.ops.op.pinch.strength","shapes.ops.op.pinch.strength"] {
            assert!(r.describe(field).unwrap()["fact"].is_string(), "{field}");
        }
        assert_eq!(r.describe("/sculpt/ops/0/pinch").unwrap()["field"], "sculpt.ops.pinch");
        assert!(r.describe("/sculpt/ops/0/op/strength").is_err());
        let e=r.describe("/parts/0/params/shapes/2/r").unwrap_err().downcast::<gb_core::diagnostic::Diagnostic>().unwrap();
        for p in ["parts.params.prims.shapes.cone.r","parts.params.prims.shapes.sweep.r"] {
            assert!(e.allowed["enum"].as_array().unwrap().contains(&json!(p)),"{e:?}");
        }
        assert_eq!(e.code,"field.ambiguous");
        for path in ["/parts/0/params/rails/0/from/joint","/limbs/2/connect/0/1/mode",
            "body.params.radial_body.shapes.plate.length"] {
            assert!(r.describe(path).is_err(), "{path}");
        }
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
