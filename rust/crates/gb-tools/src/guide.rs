//! `guide`: how to do one thing, from the pages in `rust/docs`. The pages are
//! built into the program, so they match it and need no checkout.

/// A page's name, when to read it, and its text.
type Page = (&'static str, &'static str, &'static str);

macro_rules! pages { ($($name:literal: $when:literal,)*) => { &[$(($name, $when, include_str!(concat!("../../../docs/", $name, ".md")))),*] } }

const PAGES: &[(&str, &[Page])] = &[
    ("Start here", pages! {
        "start": "Build a creature: the loop, and which tool does what",
        "designing-a-creature": "Design from a text brief, with a worked example",
        "research": "Turn references and footage into shapes and timing",
        "review": "Check, export and hand over a finished creature",
    }),
    ("Edit and look", pages! {
        "try": "See an edit in seconds, with no checks",
        "keep": "Save a version and optionally request named diagnostics",
        "check": "Choose which checks to run, and reuse what still stands",
        "check-glb": "Check a file that has no recipe",
        "inspect": "Find where a clip clips, pinches or tears",
        "optimize": "Search for better values against measurements",
    }),
    ("Match a reference", pages! {
        "reference-measure": "Measure proportions in an image",
        "reference-compare": "Compare every version with orthographic views",
        "anatomy": "Pin proportions so a later edit can't break them",
        "project-standards": "Share a finished creature's look across a project",
    }),
    ("Shape", pages! {
        "forms": "Which shape to build a part from, with sweeps and sharp rims",
        "clay-detail": "Finer clay for a face, a hand or a foot, and coarse clay for the rest",
        "trunk-frames": "Bend or roll the trunk, or make its sides differ",
        "creature-assembly": "Put limbs, tips and parts together",
        "limb-shape": "Give a thigh, a shoulder or a paddle its real shape, stop its skin tearing as it swings, or keep a far bend smooth in the smaller detail levels",
        "tips-and-hinges": "Feet, hands, claws and hinged pieces",
        "rows": "Scales, plates, spines and feathers, and which lies on top",
        "volumes-and-membranes": "Rest-form muscle bellies, hanging masses, webs and skin wings",
        "cages": "Change the proportions of a head, legs or any region at once",
        "sculpting": "Ridges, grooves, mouth lines, wrinkles, sockets and scars",
        "material": "Color, scales and short fur in the finished textures",
        "import": "Use a model made elsewhere",
        "presets": "Reuse a part, limb or motion in another recipe, and pass on improvements",
    }),
    ("Rig", pages! {
        "rig-workflow": "Build and check a rig before animating",
        "rig-fit": "Fit a skeleton to measured landmarks",
        "rig-inspect": "See joints, limits and skin weights",
        "rig-pose": "Pose joints at their extremes",
        "mass": "See what each part weighs, where the creature balances and which joints carry the most",
        "rig-optimize": "Improve bending without changing the rest shape",
        "rig-controls": "How a part meets the body: blends, weights, joints, slides, and separate objects",
        "skeleton": "Joints that branch, with limits and reach targets",
        "topology-edits": "Swap a tip or trunk, previewed first",
    }),
    ("Animate", pages! {
        "motion-fit": "Fit a direct action to timed 3D or calibrated image observations",
        "motion-controls": "Author motion from rest with joint tracks, explicit travel and reusable declared clips",
        "gaits": "Inspect the actual rig and author an explicit support schedule",
        "walks": "Design and refine locomotion for the actual animal",
        "motion-ops": "Waves, twists, reaches, curves and other typed moves",
        "holds": "Keep a hand, foot or prop on a bar, a surface or another limb",
        "motion-environment": "Draw and measure contact with slopes, steps and moving perches",
        "motion-audit": "Measure slipping feet, joints past their limits and stretched skin in a file",
        "touch": "See when two parts touch or go into each other, how deep, and what to turn",
        "clear": "Turn joints a little so that parts no longer go into each other, with feet and holds kept",
        "mend": "Work out a shape for skin that a bend pinches or thins, or that two parts press",
        "drivers": "Fold, raise or curl many bones from one value",
        "shapes": "Fill a pouch, move a face, flex a muscle, or stretch and squash",
        "glides": "Shoulders, hips and flippers whose root slides over the body as it bends",
        "links": "Jaws, beaks, pistons and other loops of joined bars",
        "loose": "Bellies, dewlaps, jowls and ears that swing and settle",
        "balance": "See whether a creature would tip, slip or float in a clip, and what each foot carries",
        "fluid": "Estimate the loads of uniform water or air on actual moving skin",
        "swing": "Swing a tail, a head, an ear or a limp limb with its real weight, or hang the whole body from a hand",
        "soft": "Skin that gives way where a limb presses it, and swells beside it",
        "pads": "Rest a belly or a flank on the ground, flattened by its weight",
    }),
    ("Finish", pages! {
        "blender": "Sculpt detail or clean up clips in Blender",
    }),
];

fn pages() -> impl Iterator<Item = &'static Page> { PAGES.iter().flat_map(|(_, p)| p.iter()) }

/// A heading as it is written in a link.
fn slug(heading: &str) -> String {
    heading.trim_start_matches('#').trim().to_lowercase().chars().filter_map(|c| match c { ' ' | '-' => Some('-'), c if c.is_alphanumeric() || c == '_' => Some(c), _ => None }).collect()
}

/// Each heading's line, depth and link, skipping code.
fn headings(text: &str) -> Vec<(usize, usize, String)> {
    let mut code = false;
    text.lines().enumerate().filter_map(|(i, l)| {
        if l.trim_start().starts_with("```") { code = !code; }
        let depth = l.chars().take_while(|c| *c == '#').count();
        (!code && depth > 0 && l[depth..].starts_with(' ')).then(|| (i, depth, slug(l)))
    }).collect()
}

const CORE_END: &str = "<!-- core-end -->\n\n";

fn section(text: &str, name: &str) -> Option<String> {
    let all = headings(text);
    let at = all.iter().position(|h| h.2 == name)?;
    let end = all[at + 1..].iter().find(|h| h.1 <= all[at].1).map_or(usize::MAX, |h| h.0);
    Some((text.lines().skip(all[at].0).take(end - all[at].0).collect::<Vec<_>>().join("\n") + "\n").replace(CORE_END, ""))
}

/// The sections that mention every word, those that name one in a heading first.
fn search(words: &str) -> Vec<String> {
    let words: Vec<String> = words.to_lowercase().split_whitespace().map(String::from).collect();
    let mut found = vec![];
    for (name, _, text) in pages() {
        let (all, lines) = (headings(text), text.lines().collect::<Vec<_>>());
        for (k, (line, _, link)) in all.iter().enumerate() {
            let end = all.get(k + 1).map_or(lines.len(), |h| h.0);
            let body = lines[*line..end].join("\n").to_lowercase();
            if !words.iter().all(|w| body.contains(w.as_str())) { continue; }
            let named = words.iter().filter(|w| lines[*line].to_lowercase().contains(w.as_str())).count();
            let count: usize = words.iter().map(|w| body.matches(w.as_str()).count()).sum();
            let at = if k == 0 { name.to_string() } else { format!("{name}#{link}") };
            found.push((named, count, format!("  {at:<60} {}", lines[*line].trim_start_matches('#').trim())));
        }
    }
    found.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    found.into_iter().take(12).map(|f| f.2).collect()
}

fn index() -> String {
    let mut out = String::from("globberator guide TOPIC            read the core or short page\nglobberator guide TOPIC#SECTION    read one section\nglobberator guide TOPIC#full       read the entire page\nglobberator guide WORDS            find sections that mention them\n");
    for (group, pages) in PAGES {
        out += &format!("\n{group}\n");
        for (name, when, _) in *pages { out += &format!("  {name:<22} {when}\n"); }
    }
    out
}

/// A compact map for new readers; the full index still describes every page.
fn start_index() -> String {
    let mut out = String::from("\n## Topics (read as needed)\n\n");
    for (group, topics) in PAGES {
        let names = topics.iter().filter(|p| p.0 != "start").map(|p| match p.0 {
            "mend" => "mend (corrective shapes)",
            "clear" => "clear (collision repair)",
            "glides" => "glides (sliding joints)",
            "loose" => "loose (jiggle)",
            name => name,
        }).collect::<Vec<_>>().join(", ");
        out += &format!("**{group}:** {names}\n\n");
    }
    out
}

/// What a page or a section is for, in a line.
pub fn goal(link: &str) -> String {
    let (name, part) = link.split_once('#').map_or((link, None), |(n, p)| (n, Some(p)));
    let Some((_, when, text)) = pages().find(|p| p.0 == name) else { return String::new() };
    match part.and_then(|p| section(text, p)) { Some(s) => s.lines().next().unwrap_or("").trim_start_matches('#').trim().into(), None => when.to_string() }
}

/// A task or symptom, not another copy of the guide's instructions.
fn when_to_read<'a>(name: &str, link: &str, title: &'a str) -> &'a str {
    match (name, link) {
        ("motion-fit", "noisy-observations-and-regularization") => "Fit noisy or weak observations",
        ("motion-fit", "calibrated-image-observations-optional") => "Fit measured pixels from calibrated cameras",
        ("motion-fit", "fit-segment-directions-without-forcing-source-proportions") => "Fit a differently proportioned source",
        ("motion-fit", "explicit-planted-contacts-metric-grounded-clips") => "Fit measured planted feet or other ground supports",
        ("motion-fit", "a-planted-support-across-a-periodic-seam") => "Keep a plant across the loop boundary",
        ("motion-fit", "import-bvh-observations") => "Convert a BVH capture",
        ("motion-fit", "import-c3d-markers") => "Convert C3D marker positions",
        ("motion-fit", "import-animated-glb-pivots") => "Convert animated GLB node pivots",
        ("motion-controls", "pose-the-whole-body") => "Move the body together",
        ("motion-controls", "move-the-end-of-a-limb") => "Steer a limb endpoint or target facing",
        ("motion-controls", "select-authored-clips") => "Choose clips for export",
        ("motion-controls", "small-irregular-motion") => "Add natural motion variation",
        ("motion-controls", "say-when-a-clip-is-on-the-ground") => "Declare ground intent or explicit support",
        ("motion-controls", "reuse-a-clip") => "Copy, mirror or retime an action",
        ("motion-controls", "checking-an-exported-joint-contract") => "Verify an exported joint contract",
        ("motion-controls", "grade-between-two-authored-actions") => "Blend from one authored action to another",
        ("rig-controls", "slide-a-part-along-a-line") => "Retract or telescope a part",
        ("rig-controls", "keep-weights-within-connected-regions") => "Stop unrelated nearby bones influencing skin",
        ("rig-controls", "refine-the-weights") => "Paint or exclude wrong skin influences",
        ("rig-controls", "diffuse-skin-weights-over-the-surface") => "Stop pieces tugging on each other across a gap",
        ("rig-controls", "override-a-joint-pivot") => "Move a pivot without moving skin",
        ("rig-controls", "articulation") => "Set generated limb joint intent and signed bend range",
        ("sculpting", "detailed-operations") => "Choose a specialized groove, fold or envelope",
        ("sculpting", "mouth-lines-lids-wrinkles-and-seams") => "Draw a sharp groove or raised line",
        ("sculpting", "folds-and-rolls") => "Shape broad rounded folds",
        ("sculpting", "envelopes") => "Wrap an outer clay envelope over regions",
        ("sculpting", "repair-checks") => "Diagnose unwanted clay movement or topology changes",
        ("sculpting", "editing-the-stack") => "Add, disable, reorder or change sculpt operations",
        ("sculpting", "fine-detail") => "Choose finer clay, baked textures or downstream detail",
        _ => title,
    }
}

/// Long pages have a short initial read and explicitly named deeper sections.
fn core(name: &str, text: &str) -> String {
    let Some((intro, rest)) = text.split_once(CORE_END) else { return text.to_owned() };
    let mut out = intro.to_owned();
    out.push_str("## More detail (read when relevant)\n\n");
    let lines: Vec<_> = rest.lines().collect();
    let mut parents = Vec::new();
    for (line, depth, link) in headings(rest) {
        while parents.last().is_some_and(|&p| p >= depth) { parents.pop(); }
        let indent = "  ".repeat(parents.len());
        let title = lines[line].trim_start_matches('#').trim();
        let size = section(rest, &link).map_or(0, |s| s.chars().count());
        out.push_str(&format!("{indent}- `{name}#{link}` ({size} chars): {}\n", when_to_read(name, &link, title)));
        parents.push(depth);
    }
    out.push_str(&format!("\nRead a listed section with the guide command, or `globberator guide {name}#full` for the entire page.\n"));
    out
}

/// The index, a core or whole page, a section, or sections that mention some words.
pub fn guide(topic: Option<&str>) -> anyhow::Result<String> {
    let Some(topic) = topic.map(str::trim).filter(|t| !t.is_empty()) else { return Ok(index()) };
    let (name, part) = topic.split_once('#').map_or((topic, None), |(n, p)| (n, Some(p)));
    let name = name.rsplit('/').next().unwrap_or(name).trim_end_matches(".md");
    if let Some((_, _, text)) = pages().find(|p| p.0 == name) {
        let whole = || if name == "start" { format!("{text}{}", start_index()) } else { text.replace(CORE_END, "") };
        let Some(part) = part else { return Ok(if name == "start" { whole() } else { core(name, text) }) };
        if part == "full" { return Ok(whole()) }
        return section(text, &slug(part)).ok_or_else(|| anyhow::anyhow!("{name} has no section {part:?}. It has: {}", headings(text).iter().skip(1).map(|h| h.2.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let found = search(topic);
    anyhow::ensure!(!found.is_empty(), "no guide mentions {topic:?}. globberator find {topic:?} looks for the tool, and guide with no topic lists the pages");
    Ok(format!("Sections that mention {topic:?}. Read one with globberator guide TOPIC#SECTION\n\n{}\n", found.join("\n")))
}

/// Where to read about a warning, by the check it came from.
pub fn for_warning(flag: &serde_json::Value) -> Option<&'static str> {
    Some(match flag["source"].as_str()? {
        "buried" => "rows",
        "material" => "material",
        "object" => "rig-controls#separate-objects",
        "layer" => "rows#keep-overlapping-pieces-in-order",
        "slide" => "rig-controls#slide-a-part-along-a-line",
        "link" => "links",
        "glide" => "glides",
        "soft" => "soft",
        "clipping" if flag["metric"] == "exported touch maximum" => "touch",
        "clipping" | "deformation" => "inspect",
        "rom" => "rig-pose",
        "restFusion" => "rig-workflow#build-it-in-a-clear-pose",
        "lock" | "design" => "reference-compare",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_listed_and_every_link_leads_somewhere() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        let files: std::collections::BTreeSet<String> = gb_core::file_access::read_dir(&dir).unwrap().filter_map(|f| f.unwrap().file_name().into_string().ok()?.strip_suffix(".md").map(String::from)).collect();
        assert_eq!(files, pages().map(|p| p.0.to_string()).collect());
        for (name, _, text) in pages() {
            for link in text.split("](").skip(1).filter_map(|l| l.split(')').next()) {
                if link.contains("://") { continue; }
                if link.starts_with("..") { assert!(dir.join(link.split('#').next().unwrap()).exists(), "{name} links to {link}"); continue; }
                let (page, part) = link.split_once('#').unwrap_or((link, ""));
                let page = if page.is_empty() { *name } else { page.trim_end_matches(".md") };
                let Some(target) = pages().find(|p| p.0 == page) else { panic!("{name} links to {link}") };
                assert!(part.is_empty() || section(target.2, part).is_some(), "{name} links to {link}");
            }
        }
        for source in ["buried", "object", "material", "layer", "slide", "link", "glide", "soft", "clipping", "deformation", "rom", "restFusion", "lock", "design"] {
            guide(for_warning(&serde_json::json!({"source": source}))).unwrap();
        }
        // The start and review pages send people to topics by name.
        for page in ["start", "review"] { for word in guide(Some(page)).unwrap().split("See `").skip(1) { guide(Some(word.split('`').next().unwrap())).unwrap(); } }
    }

    /// A reader copies these, so they must read as JSON and name commands that exist. This
    /// doesn't build them: whether a recipe takes what an example says is for the tests of that tool.
    #[test]
    fn every_example_can_be_copied() {
        let is_json = |s: &str| serde_json::from_str::<serde_json::Value>(s).is_ok();
        for (name, _, text) in pages() {
            for (kind, code) in text.split("\n```").skip(1).step_by(2).filter_map(|b| b.split_once('\n')) {
                match kind {
                    // A whole file, some fields of one, some items of a list, or one on each line.
                    "json" => assert!(is_json(code) || is_json(&format!("{{{code}}}")) || is_json(&format!("[{code}]")) || code.lines().all(is_json), "{name}: this example is not JSON:\n{code}"),
                    _ => for line in code.lines() {
                        let Some(command) = line.trim().strip_prefix("globberator ").and_then(|c| c.split_whitespace().next()) else { continue };
                        assert!(crate::actions::commands().contains(&command), "{name}: no command {command:?} in {line:?}");
                    },
                }
            }
            // An option that isn't there would teach readers to ask for it.
            for command in text.split("globberator ").skip(1).map(|c| c.split(['`', '\n', '#']).next().unwrap()) {
                let argv: Vec<String> = command.split_whitespace().map(String::from).collect();
                if let Err(e) = crate::actions::known(&argv) { panic!("{name}: {command:?}: {e}"); }
            }
            // One name for the command. Only the Blender step needs a checkout.
            assert!(!text.contains("pf.py") && !text.contains("pf ") && (*name == "blender" || !text.contains("blender_tools.py")), "{name} calls the program by another name");
        }
    }

    #[test]
    fn start_lists_every_other_topic_once_in_its_group() {
        let start = guide(Some("start")).unwrap();
        let map = start.split_once("## Topics (read as needed)").unwrap().1;
        for (group, topics) in PAGES {
            let line = map.lines().find(|l| l.starts_with(&format!("**{group}:**"))).unwrap();
            let names: Vec<_> = line.split_once(":** ").unwrap().1.split(", ").map(|s| s.split(' ').next().unwrap()).collect();
            assert_eq!(names, topics.iter().map(|p| p.0).filter(|name| *name != "start").collect::<Vec<_>>());
        }
        assert!(!guide(Some("start#the-loop")).unwrap().contains("## Topics"));
        assert_eq!(guide(Some("rust/docs/start.md")).unwrap(), start);
    }

    #[test]
    fn a_topic_a_section_or_words() {
        assert!(guide(None).unwrap().contains("rows "));
        assert!(guide(Some("rows")).unwrap().starts_with("# Thin pieces"));
        assert_eq!(guide(Some("rust/docs/rows.md")).unwrap(), guide(Some("rows")).unwrap());
        let part = guide(Some("rows#keep-overlapping-pieces-in-order")).unwrap();
        assert!(part.starts_with("## Keep overlapping") && part.len() < guide(Some("rows")).unwrap().len());
        assert!(guide(Some("feathers")).unwrap().contains("rows"));
        assert!(guide(Some("rows#nothing")).unwrap_err().to_string().contains("keep-overlapping"));
        assert!(guide(Some("zzzz")).is_err());
    }

    #[test]
    fn progressive_pages_keep_sections_and_explicit_full_view() {
        for name in ["motion-fit", "motion-controls", "rig-controls", "sculpting"] {
            let (_, _, text) = pages().find(|p| p.0 == name).unwrap();
            let (intro, rest) = text.split_once(CORE_END).unwrap();
            let short = guide(Some(name)).unwrap();
            let full = guide(Some(&format!("{name}#full"))).unwrap();
            assert_eq!(full, text.replace(CORE_END, ""));
            assert!(short.starts_with(intro));
            assert!(short.len() < full.len());
            assert!(!short.contains(CORE_END) && !full.contains(CORE_END));
            for (_, _, link) in headings(rest) {
                let query = format!("{name}#{link}");
                let selected = guide(Some(&query)).unwrap();
                assert!(short.contains(&format!("`{query}` ({} chars)", selected.chars().count())), "{query}");
                assert_eq!(selected, section(text, &link).unwrap());
                assert!(!selected.contains(CORE_END));
                assert_eq!(guide(Some(&format!("rust/docs/{name}.md#{link}"))).unwrap(), selected);
                assert!(full.contains(selected.trim_end()));
            }
        }
        assert_eq!(guide(Some("rows#full")).unwrap(), guide(Some("rows")).unwrap());
        assert_eq!(guide(Some("start#full")).unwrap(), guide(Some("start")).unwrap());
        assert!(guide(None).unwrap().contains("TOPIC#full"));
        assert!(guide(Some("tug")).unwrap().contains("rig-controls#diffuse-skin-weights-over-the-surface"));
        for (name, parent, child) in [
            ("sculpting", "detailed-operations", "folds-and-rolls"),
            ("motion-fit", "explicit-planted-contacts-metric-grounded-clips", "a-planted-support-across-a-periodic-seam"),
            ("motion-controls", "reuse-a-clip", "checking-an-exported-joint-contract"),
        ] {
            let short = guide(Some(name)).unwrap();
            let parent = format!("- `{name}#{parent}`");
            let child = format!("  - `{name}#{child}`");
            let parent_at = short.lines().position(|line| line.starts_with(&parent)).unwrap();
            let child_at = short.lines().position(|line| line.starts_with(&child)).unwrap();
            assert!(parent_at < child_at);
        }
        // This subsection's parent is already in the core, not in the list.
        assert!(guide(Some("motion-fit")).unwrap().lines()
            .any(|line| line.starts_with("- `motion-fit#noisy-observations-and-regularization`")));
    }

}
