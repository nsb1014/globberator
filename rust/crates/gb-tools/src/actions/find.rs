//! `find`: from words for a problem to the few tools for it. Plain word matching, the same every time.
use super::*;
use std::collections::{BTreeSet, HashMap};

/// Words that say nothing about which tool.
const EMPTY: &str = "a an the i im my me it its is are was be been being do does did how what which when where why who to of in on at by for from with without and or but not no than then that this these those there \
    want need would like can could should will cant dont doesnt isnt have has had get gets got make makes made so too very really just some any all thing something one two if as into about you your we our they them their use using way please help tool command after before while during only more most creature animal bit through";

/// Words that mean much the same here.
const ALIKE: &[&str] = &[
    "limb arm leg flipper fin wing paddle", "foot paw hoof hand toe claw", "slip slide skate drift moonwalk", "intersect overlap penetrate clip collide collision inside poke cross",
    "lose loss", "inflate puff swell bulge blow", "face cheek snout muzzle mouth jaw", "ground floor", "many count budget number", "collapse flat flatten pinch thin cave crush crumple", "tear rip split hole crack", "stretch distort warp deform deformation", "gap float detach disconnect hover", "differ mismatch difference match compare against",
    "silhouette outline profile contour", "reference photo photograph footage image picture drawing concept", "undo revert restore recover rollback back previous earlier", "fast quick rapid speed slow instant", "export deliver ship send",
    "show see look view draw render preview", "measure test inspect audit examine", "fix repair correct improve", "wobble jiggle swing bounce sway flop", "joint bone skeleton rig", "video movie film record", "heavy weigh weight mass", "balance stand topple",
    "clip animation motion movement action", "loop cycle seam", "bend rotate turn angle", "drag pull tug", "tuck fold close", "squat crouch kneel sink", "stand upright", "location place position target spot", "rubber elastic stretch", "belly stomach torso trunk body trunk", "color colour paint", "shape form", "size scale big bigger small smaller", "reuse share copy", "list available", "horn spike antler", "mount attach attachment", "version save snapshot", "lod triangle polygon poly", "shoulder hip", "elbow knee wrist ankle",
];

/// A word without its ending, so that `slides`, `sliding` and `slide` are one.
fn stem(word: &str) -> String {
    let mut w: String = word.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    match w.as_str() { "feet" => return "foot".into(), // On a fish, and not a size.
        "scales" => return "scales".into(), "hooves" => return "hoof".into(), "knives" => return "knife".into(), "vertices" => return "vertex".into(), "torn" | "tore" => return "tear".into(), "bent" => return "bend".into(), "went" | "goes" => return "go".into(), _ => {} }
    if !w.is_ascii() { return w; }
    for (end, to, least) in [("ies", "y", 5), ("sses", "ss", 6), ("ing", "", 6), ("ed", "", 5), ("ly", "", 6), ("es", "e", 5), ("s", "", 4)] {
        if w.len() >= least && w.ends_with(end) && !(end == "s" && (w.ends_with("ss") || w.ends_with("us") || w.ends_with("is"))) {
            w.truncate(w.len() - end.len());
            w += to;
            let b = w.as_bytes();
            if ["ing", "ed"].contains(&end) && b.len() > 3 && b[b.len() - 1] == b[b.len() - 2] && !matches!(b[b.len() - 1], b'l' | b's' | b'e') { w.pop(); }
            break;
        }
    }
    if w.len() > 3 && w.ends_with('e') { w.pop(); }
    w
}
fn stems(text: &str) -> Vec<String> { text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(stem).collect() }

/// One row of the index: a use of an action, or an exact field/help lookup.
enum Row { Use(&'static Action, &'static Way), Lookup(String, String, bool) }

struct Entry { row: Row, /// Each word and how much it says here: a name most, then the words for the problem, then the rest.
    words: HashMap<String, f64> }

fn entries() -> &'static (Vec<Entry>, HashMap<String, BTreeSet<usize>>) {
    static ALL: std::sync::OnceLock<(Vec<Entry>, HashMap<String, BTreeSet<usize>>)> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut out = vec![];
        let make = |row: Row, parts: &[(&str, f64)]| {
            let mut words: HashMap<String, f64> = HashMap::new();
            for (text, by) in parts { for w in stems(text) { let v = words.entry(w).or_default(); *v = v.max(*by); } }
            Entry { row, words }
        };
        for a in ACTIONS {
            let args = a.args().map(|x| format!("{} ", x.name)).collect::<String>();
            for w in a.ways { out.push(make(Row::Use(a, w), &[(a.name, 3.0), (w.words, 3.0), (w.does, 3.0), (a.does, 1.5), (a.gives, 1.0), (a.reads, 0.5), (&args, 0.7), (a.needs, 2.0)])); }
        }
        for (target, terms, words) in FIELDS {
            let is_help = target.starts_with("help");
            let route = if is_help { target.to_string() } else {
                // Every indexed field must resolve to an actual parser-owned path.
                let Some(path) = crate::fields::canonical(target).ok().flatten() else { continue };
                path
            };
            out.push(make(Row::Lookup(route, terms.to_string(), is_help),
                &[(target, 3.0), (terms, 2.5), (words, 3.0)]));
        }
        let mut alike: HashMap<String, BTreeSet<usize>> = HashMap::new();
        for (i, group) in ALIKE.iter().enumerate() { for w in stems(group) { alike.entry(w).or_default().insert(i); } }
        (out, alike)
    })
}

/// Whether what an action takes includes what was asked for.
fn takes(what: &str, reads: Option<&str>) -> bool {
    reads.is_none_or(|x| match x { "glb" => what.contains("GLB"), "image" => what.contains("PNG") || what.contains("image"), x => what.contains(x) })
}

/// Lookup rows retain their edit/task discovery categories.
fn lookup_kind(help: bool) -> &'static str { if help { "start" } else { "edit" } }

/// How well one word of the question fits an entry: the word itself, or one like it for a little over half.
fn fits(word: &str, e: &Entry, alike: &HashMap<String, BTreeSet<usize>>) -> f64 {
    let own = e.words.get(word).copied().unwrap_or(0.0);
    let Some(groups) = alike.get(word) else { return own };
    e.words.iter().filter(|(w, _)| alike.get(*w).is_some_and(|g| !g.is_disjoint(groups))).map(|(_, v)| 0.6 * v).fold(own, f64::max)
}

// Unqualified requests for a picture say which medium is wanted, not which
// modeling operation to perform. Resolve equal lexical matches in favor of
// tools that directly return that medium. More specific field/repair
// queries keep their ordinary word scores and ordering.
#[derive(Clone,Copy)]
enum PictureIntent { Still, Clip, Range }

fn picture_intent(asked:&[String])->Option<PictureIntent> {
    let visual=stems("picture image see look view show draw render preview");
    let still=stems("model asset recipe glb mesh creature body");
    let clips=stems("clip animation motion frames walk walking run running idle jump swim fly");
    let ranges=stems("joint bone rotation range limits rom motion");
    let all_in=|terms:&[String]|asked.iter().all(|w|visual.contains(w)||terms.contains(w));
    let wants_picture=asked.iter().any(|w|visual.contains(w));
    let wants_range=asked.iter().any(|w|w==&stem("range")||w==&stem("limits")||w=="rom");
    if wants_range && all_in(&ranges) {return Some(PictureIntent::Range);}
    if wants_picture && asked.iter().any(|w|clips.contains(w)) && all_in(&clips) {return Some(PictureIntent::Clip);}
    if wants_picture && all_in(&still) {return Some(PictureIntent::Still);}
    None
}

fn picture_match(row:&Row,intent:Option<PictureIntent>)->bool {
    let Row::Use(a,w)=row else{return false;};
    match intent {
        Some(PictureIntent::Range)=>a.name=="rom"&&!w.run.contains("--show"),
        Some(PictureIntent::Clip)=>matches!(a.name,"try"|"render")&&w.run.contains("--clip")
            && !w.run.contains("--paths")&&!w.run.contains("--against")&&!w.run.contains("--show"),
        Some(PictureIntent::Still)=>matches!(a.name,"try"|"render")&&!w.run.contains("--clip")
            && !w.run.contains("--show")&&!w.run.contains("--bone")&&!w.run.contains("--wire")
            && !w.run.contains("--watch")&&!w.run.contains("ops.json"),
        None=>false,
    }
}

pub(super) fn rows(query: &str, most: usize, kind: Option<&str>, reads: Option<&str>) -> Vec<Value> {
    let (all, alike) = entries();
    let empty: BTreeSet<String> = stems(EMPTY).into_iter().collect();
    let mut asked: Vec<String> = stems(query);
    let whole = asked.join(" ");
    if asked.iter().any(|w| !empty.contains(w)) { asked.retain(|w| !empty.contains(w)); }
    // Both spellings denote the same morph/shape-key term. Preserve word
    // order so "shape blend order" remains the separate geometry lookup.
    if asked.len()==2 && asked[0]==stem("blend") && asked[1]==stem("shape") {asked=vec![stem("blendshape")];}
    let picture=picture_intent(&asked);
    asked.sort();
    asked.dedup();
    if asked.is_empty() { return vec![]; }
    let fit: Vec<Vec<f64>> = all.iter().map(|e| asked.iter().map(|w| fits(w, e, alike)).collect()).collect();
    // A word that few entries have says more.
    let rare: Vec<f64> = (0..asked.len()).map(|k| (1.0 + all.len() as f64 / (1.0 + fit.iter().map(|f| f[k] / 3.0).sum::<f64>())).ln()).collect();
    let wanted = |row: &Row| {
        let (k, r) = match row { Row::Use(a, _) => (a.kind.name(), a.reads), Row::Lookup(_, _, help) => (lookup_kind(*help), if *help { "nothing" } else { "a recipe" }) };
        kind.is_none_or(|x| x == k) && takes(r, reads)
    };
    let mut ranked: Vec<(f64, usize)> = all.iter().enumerate().filter(|(_, e)| wanted(&e.row)).map(|(i, e)| {
        let met = fit[i].iter().zip(&rare).filter(|(f, _)| **f > 0.0).map(|(_, r)| r).sum::<f64>() / rare.iter().sum::<f64>();
        let sum: f64 = fit[i].iter().zip(&rare).map(|(f, r)| f * r).sum();
        let named = matches!(&e.row, Row::Use(a, _) if stems(a.name).join(" ") == whole);
        // One that meets the whole question is better than one that meets a word of it well.
        (sum * (0.4 + 0.6 * met) + if named { 1000.0 } else { 0.0 }, i)
    }).collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0)
        .then_with(||picture_match(&all[b.1].row,picture).cmp(&picture_match(&all[a.1].row,picture)))
        .then(a.1.cmp(&b.1)));
    let best = ranked.first().map_or(0.0, |r| r.0);
    if best < 2.0 { return vec![]; }
    let mut out: Vec<Value> = vec![];
    let mut had: Vec<String> = vec![];
    let mut add = |row: &Row, out: &mut Vec<Value>| {
        let name = match row { Row::Use(a, _) => a.name, Row::Lookup(p, ..) => p.as_str() };
        if had.iter().any(|h| h == name) || out.len() >= most { return; }
        had.push(name.into());
        out.push(tell(row));
    };
    for (score, i) in &ranked {
        if *score < 0.35 * best || out.len() >= most { break; }
        add(&all[*i].row, &mut out);
    }
    out
}

fn field_route(path: &str) -> Value {
    json!({"run":format!("globberator describe --field {path}"),"call":{"tool":"describe","arguments":{"field":path}}})
}

fn tell(row: &Row) -> Value {
    match row {
        Row::Use(a, w) => {
            let mut v = json!({"action": a.name, "goal": w.does, "kind": a.kind.name(),
                "lookup": "command help", "run": format!("globberator help {}", a.name),
                "call": {"tool":"help","arguments":{"command":a.name}},
                "syntax": format!("globberator {}", way_syntax(a, w.run)),
                "takes": a.reads, "gives": a.gives, "writes": a.way_writes(w).name(), "time": a.way_time(w)});
            if let Some(why) = cli_only(a, w.run) { v["cliOnly"] = json!(why); }
            if !a.limits.is_empty() { v["limits"] = json!(a.limits); }
            if !a.way_needs(w).is_empty() { v["needs"] = json!(a.way_needs(w)); }
            v
        }
        Row::Lookup(route, terms, help) => {
            if *help {
                let command = route.strip_prefix("help ").unwrap_or("");
                let mut v = json!({"goal": format!("Command help: {}", if command.is_empty() { "all commands" } else { command }), "kind": "start", "run": format!("globberator {route}"), "call": {"tool": "help", "arguments": {"command": command}}, "writes": "nothing", "time": "instant"});
                if command.is_empty() { v["call"]["arguments"] = json!({}); }
                if terms.contains("Blender") {
                    v["alsoRun"] = json!("python3 blender_tools.py handoff RECIPE --out DIR");
                    v["cliOnly"] = json!("the handoff is a Python/Blender action in a checkout, not a globberator command");
                    v["needs"] = json!("Blender and a compiled globberator executable");
                }
                return v;
            }
            let mut v = field_route(route);
            v["goal"] = json!(terms);
            v["kind"] = json!("edit");
            v["recipeField"] = json!(route);
            v["writes"] = json!("nothing");
            v["time"] = json!("instant");
            v["fieldLookup"] = field_route(route);
            v
        }
    }
}

/// The tools for some words, or a short index of all of them.
pub fn find(query: &str, most: usize, kind: Option<&str>, reads: Option<&str>) -> Result<Value> {
    if let Some(k) = kind { if !Kind::ALL.iter().any(|x| x.1 == k) { bail!("--kind is {}, got {k}", Kind::ALL.map(|x| x.1).join(", ")); } }
    if let Some(r) = reads { if !["recipe", "glb", "image", "preset"].contains(&r) { bail!("--reads is recipe, glb, image or preset, got {r}"); } }
    if !(1..=50).contains(&most) { bail!("--most is 1 to 50, got {most}"); }
    if query.trim().is_empty() {
        let groups: Vec<Value> = Kind::ALL.iter().filter(|k| kind.is_none_or(|x| x == k.1)).map(|(k, name, title)| json!({"kind": name, "for": title, "actions": ACTIONS.iter().filter(|a| a.kind == *k && takes(a.reads, reads)).map(|a| a.name).collect::<Vec<_>>()})).filter(|g| !g["actions"].as_array().unwrap().is_empty()).collect();
        return Ok(json!({"index": groups, "next": "find QUERY: tools and fields; help COMMAND: arguments and sections; describe --field PATH: exact recipe facts; skills: optional skills."}));
    }
    // An exact schema path is not a fuzzy search. Keep ordinary word searches
    // (including "motion") and task help routes unchanged.
    let path=query.trim();
    if (path.contains('.') || path.starts_with('/') || path.contains('['))
        && kind.is_none_or(|k|k=="look") && reads.is_none_or(|r|r=="recipe") {
        if let Some(field)=crate::fields::canonical(path)? {
            let mut hit=field_route(&field);
            hit["action"]=json!("describe"); hit["recipeField"]=json!(field);
            hit["goal"]=json!("Look up one exact recipe field"); hit["kind"]=json!("look");
            hit["gives"]=json!("what it takes, units, defaults and limits"); hit["writes"]=json!("nothing"); hit["time"]=json!("instant");
            return Ok(json!({"query":query,"found":[hit],"next":"Exact field lookup."}));
        }
    }
    let found = rows(query, most, kind, reads);
    let next = if found.is_empty() { "Nothing fits those words. find alone lists the index." } else { "help ACTION says all that one takes; describe --field PATH gives exact field facts." };
    Ok(json!({"query": query, "found": found, "next": next}))
}

const WRITES: [Writes; 4] = [Writes::Nothing, Writes::Files, Writes::Project, Writes::Recipe];

/// The same, to read.
pub fn find_text(v: &Value) -> String {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut out = String::new();
    for g in v["index"].as_array().into_iter().flatten() {
        let names = g["actions"].as_array().unwrap().iter().map(s).collect::<Vec<_>>().join(", ");
        out += &format!("{}\n  {}\n", s(&g["for"]), wrap(&names, 2, 2, 100));
    }
    for (i, r) in v["found"].as_array().into_iter().flatten().enumerate() {
        let what = if r["recipeField"].is_string() { format!("a recipe's {}", s(&r["recipeField"])) } else { format!("{}, {}", s(&r["kind"]), s(&r["time"])) };
        out += &format!("{}. {} ({what})\n", i + 1, s(&r["goal"]));
        if let Some(syntax) = r["syntax"].as_str() {
            out += &format!("   Syntax: {syntax}\n   Help: {}\n", s(&r["run"]));
        } else {
            out += &format!("   {}\n", s(&r["run"]));
        }
        if r["alsoRun"].is_string() { out += &format!("   External syntax: {}\n", s(&r["alsoRun"])); }
        if r["fieldLookup"]["run"].is_string() && r["fieldLookup"]["run"] != r["run"] { out += &format!("   Field: {}\n", s(&r["fieldLookup"]["run"])); }
        for (k, say) in [("needs", "Needs"), ("cliOnly", "Only in the command line:")] { if r[k].is_string() { out += &format!("   {say} {}\n", wrap(&s(&r[k]), 11, 3, 110)); } }
        if r["action"].is_string() {
            out += &format!("   Action gives {}\n", wrap(&s(&r["gives"]), 16, 3, 110));
            if let Some(w) = WRITES.iter().find(|w| r["writes"] == w.name()) { out += &format!("   Action {}\n", w.says()); }
            for (k, say) in [("limits", "Limits:")] { if r[k].is_string() { out += &format!("   {say} {}\n", wrap(&s(&r[k]), 11, 3, 110)); } }
        }
    }
    out + &format!("\n{}\n", s(&v["next"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_distinguishes_asset_appearance_from_file_integrity() {
        for (query, expected) in [
            ("verify the animation", "try"),
            ("check my model looks right", "render"),
            ("is this GLB file corrupt or unreadable", "validate"),
            ("inspect appearance of the exported model", "render"),
            ("is anything broken in this export", "render"),
        ] {
            let found = find(query, 5, None, None).unwrap();
            assert_eq!(found["found"][0]["action"], expected, "{query}: {found}");
            if query == "is anything broken in this export" {
                assert_eq!(found["found"][1]["action"], "validate", "{query}: {found}");
            }
        }
    }

    #[test]
    fn field_discovery_reports_its_own_description_in_json_and_text() {
        // These are two distinct established field hits, not the exact-path
        // shortcut. The discovery label must come from the matching row.
        let mut goals = BTreeSet::new();
        for (query, path) in [("hollow cheeks", "sculpt"), ("hollow body", "parts.params.prims.shapes")] {
            let found = find(query, 5, None, None).unwrap();
            let field = found["found"].as_array().unwrap().iter()
                .find(|v| v["recipeField"] == path).unwrap_or_else(|| panic!("{query}: {found}"));
            let goal = field["goal"].as_str().unwrap();
            assert!(FIELDS.iter().any(|(target, terms, _)| *target == path && *terms == goal), "{query}: {field}");
            assert!(find_text(&found).contains(goal), "{query}: {field}");
            assert!(goals.insert(goal.to_owned()), "{query}: {field}");
        }
        assert_eq!(goals.len(), 2);
    }
}
