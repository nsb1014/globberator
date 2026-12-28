//! Convert generated file stems, not semantic labels or caller-selected paths.
//! Compare canonically equivalent and case-insensitive names without changing
//! valid on-disk spelling. Allocate a whole output set before writing files.
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;

/// A fixed extension (or empty suffix for folders), and a byte budget for the
/// whole component. The output order matches the input, but distinct stems'
/// names do not depend on input order.
pub(crate) fn names(stems: &[String], suffix: &str, limit: usize) -> Vec<String> {
    let key = |s: &str| {
        s.nfc().flat_map(char::to_uppercase).flat_map(char::to_lowercase).nfc().collect::<String>()
    };
    let bad = |c: char| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    let valid = |stem: &str| {
        let leaf = format!("{stem}{suffix}");
        let head = leaf.split('.').next().unwrap_or("").trim_end_matches(' ').to_uppercase();
        let device = matches!(head.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || ["COM", "LPT"].iter().any(|p| head.strip_prefix(*p).is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")));
        !stem.is_empty() && !stem.ends_with([' ', '.']) && !leaf.is_empty() && leaf.len() <= limit
            && !leaf.ends_with([' ', '.']) && !leaf.chars().any(bad) && !device
    };
    let mut order: Vec<_> = (0..stems.len()).collect();
    order.sort_by(|&a, &b| stems[a].cmp(&stems[b]).then(a.cmp(&b)));
    let mut taken = BTreeSet::new();
    let mut out = vec![String::new(); stems.len()];
    // Reserve valid names first: hashed fallbacks must not consume an
    // otherwise usable exact spelling. Case collisions choose lexically.
    for &i in &order {
        let stem = &stems[i];
        let leaf = format!("{stem}{suffix}");
        if valid(stem) && taken.insert(key(&leaf)) { out[i] = leaf; }
    }
    for i in order {
        if !out[i].is_empty() { continue; }
        let stem = &stems[i];
        let hash = format!("{:x}", Sha256::digest(stem.as_bytes()));
        let clean: String = stem.chars().map(|c| if bad(c) { '_' } else { c }).collect();
        let clean = clean.trim_matches([' ', '.']);
        // The prefix is for readability only. The original spelling is in the
        // hash and still in the calling report; never truncate a UTF-8 codepoint.
        let budget = limit - suffix.len() - 1 - 16 - 21; // room for hash and disambiguating counter
        let mut end = clean.len().min(budget);
        while !clean.is_char_boundary(end) { end -= 1; }
        let prefix = clean[..end].trim_end_matches([' ', '.']);
        let prefix = if prefix.is_empty() { "file" } else { prefix };
        for n in 0usize.. {
            let part = if n == 0 { format!("{prefix}~{}", &hash[..16]) } else { format!("{prefix}~{}-{n}", &hash[..16]) };
            // A dotted reserved stem can remain reserved even after appending a
            // hash; use a safe prefix rather than keep the old device spelling.
            let part = if valid(&part) { part } else { format!("file~{}-{n}", &hash[..16]) };
            let leaf = format!("{part}{suffix}");
            if taken.insert(key(&leaf)) { out[i] = leaf; break; }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write, time::{SystemTime, UNIX_EPOCH}};

    #[test]
    fn portable_names_preserve_spelling_and_separate_equivalent_names_on_disk() {
        let long = "骨".repeat(160);
        let stems: Vec<String> = ["ordinary", "space here", "Élan", "東京", "犬", "Café", "Cafe\u{301}", "CAFÉ",
            "Side", "side", "CON", "aux.note", "LPT¹", "view:detail", "trailing.", "trailing ", "front/back", "arm\\wrist", &long]
            .map(String::from).to_vec();
        let leaves = names(&stems, ".png", 255);
        for i in 0..5 { assert_eq!(leaves[i], format!("{}.png", stems[i])); }
        assert_eq!(leaves[5..8].iter().filter(|n| !n.contains('~')).count(), 1);
        assert_eq!(leaves[8..10].iter().filter(|n| !n.contains('~')).count(), 1);
        assert!(leaves[10..].iter().all(|n| n.contains('~') && n.len() <= 255));
        // A different traversal can produce the same per-stem mapping.
        let mut reversed = stems.clone();
        reversed.reverse();
        let mut other = names(&reversed, ".png", 255);
        other.reverse();
        assert_eq!(other, leaves);
        let key = |p: &String| p.nfc().flat_map(char::to_uppercase).flat_map(char::to_lowercase).nfc().collect::<String>();
        assert_eq!(leaves.iter().map(key).collect::<BTreeSet<_>>().len(), leaves.len());
        let dir = std::env::temp_dir().join(format!("gb-generated-names-{}-{}", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        for (i, name) in leaves.iter().enumerate() {
            let path = dir.join(name);
            assert_eq!(path.parent(), Some(dir.as_path()));
            fs::File::create_new(&path).unwrap().write_all(stems[i].as_bytes()).unwrap();
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), stems.len());
        for (stem, leaf) in stems.iter().zip(&leaves) { assert_eq!(fs::read(dir.join(leaf)).unwrap(), stem.as_bytes()); }
        fs::remove_dir_all(dir).unwrap();
    }
}
