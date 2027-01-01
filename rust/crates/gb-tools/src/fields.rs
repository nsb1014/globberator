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

    // Match a whole literal child key. In a pointer it is one token; in a
    // dotted path a channel may occupy two words. Prefer the longest actual
    // key and exact over template at equal length; refuse competing templates.
    fn next(&self, at: &str, words: &[Word], pointer: bool) -> Option<(String, usize)> {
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
        Some((format!("{at}.{key}"), count))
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
            if row_array(&at) {
                if words[i].index() {
                    i += 1;
                    if i == words.len() { break; }
                } else if pointer {
                    return None;
                }
            }
            let through_name = || {
                if named_map(&at) && words[i].key().is_some() && i+1 < words.len() {
                    self.next(&at, &words[i+1..], pointer).map(|(key, n)| (key, n+1))
                } else { None }
            };
            // In a JSON Pointer a named map entry is a real key, even when
            // it happens to be named "copy" or "shape". On a dot path prefer
            // the direct child; remember a competing map-entry interpretation
            // for the case where the full direct path cannot be resolved.
            let found = if pointer && named_map(&at) {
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
            bail!("no exact field lookup for {path:?}; ambiguous written path; use one exact field path: {}.",
                paths.join(", "));
        }
        let canonical = match &written {
            Some(Written::Known(at)) => at.as_str(),
            _ => path,
        };
        let fact = self.facts.get(canonical);
        let children = self.children.get(canonical);
        if fact.is_none() && children.is_none() {
            let mut tried = path.to_owned();
            if let Some(Written::Missing { at, tail }) = &written {
                if let Some((kinds, paths)) = self.required_op_kind(at, tail) {
                    bail!("no exact field lookup for {path:?}; put the op's kind after ops: {at}.KIND.{tail}, where KIND is {}; try {}.",
                        kinds.join(", "), paths.join(", "));
                }
                tried = format!("{at}.{tail}");
            }
            let suggestions = self.suggestions(&tried);
            let hint = if suggestions.is_empty() { String::new() }
                else { format!("; try {}", suggestions.join(", ")) };
            bail!("no exact field lookup for {path:?}{hint}. Field lookup currently covers motion fields; other fields still have their existing descriptions.");
        }
        let mut value = json!({"field": canonical});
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
        let suffix = format!(".{path}");
        let mut ends: Vec<_> = paths.iter().filter(|p| p.ends_with(&suffix)).copied().collect();
        if !ends.is_empty() {
            ends.sort_by_key(|p| (p.len(), *p));
            return ends.into_iter().take(3).map(str::to_owned).collect();
        }
        // A short exact suffix may give a useful suggestion, but unrelated
        // recipe roots have no migrated facts yet. Do not rank motion fields
        // just because they happen to share a few letters.
        if !self.children.contains_key(path.split('.').next().unwrap_or("")) {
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
        let op=r.describe("motion.clips.sway.ops[0].limb").unwrap_err().to_string();
        assert!(op.contains("put the op's kind after ops: motion.clips.ops.KIND.limb"), "{op}");
        for &kind in r.children["motion.clips.ops.op"].keys() {
            let p=format!("motion.clips.ops.{kind}.limb");
            assert_eq!(op.contains(&p), r.known(&p), "{kind}: {op}");
        }
        let short=r.describe("hold.at").unwrap_err().to_string();
        assert!(short.contains("motion.clips.ops.hold.at"), "{short}");
        let typo=r.describe("motion.clips.rootMoton").unwrap_err().to_string();
        assert!(typo.contains("motion.clips.rootMotion"), "{typo}");
        let outside=r.describe("limbs.radii").unwrap_err().to_string();
        assert!(!outside.contains("; try ") && !outside.contains("motion.clips"), "{outside}");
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
        let e=r.describe("motion.clips.scene.objects.shape.keys").unwrap_err().to_string();
        assert!(e.contains("ambiguous written path"),"{e}");
        for p in ["motion.clips.scene.objects.keys","motion.clips.objects.shape.keys"] {
            assert!(e.contains(p),"{e}");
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
