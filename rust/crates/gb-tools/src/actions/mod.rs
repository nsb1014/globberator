//! What the program can do: the help, `find`, the options a command takes and the MCP tools, all from one table.
mod find;
mod table;
pub use find::{find, find_text};
pub use table::{ACTIONS, FIELDS};

use crate::cmd::Args;
use anyhow::{bail, Result};
use gb_core::diagnostic::Diagnostic;
use serde_json::{json, Map, Value};

/// What an action is for. Looking and measuring change nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Start, Look, Measure, Edit, Repair, Share }
impl Kind {
    pub const ALL: [(Kind, &'static str, &'static str); 6] = [
        (Kind::Start, "start", "Start and find out"), (Kind::Look, "look", "Look at it"), (Kind::Measure, "measure", "Measure"), (Kind::Edit, "edit", "Edit"),
        (Kind::Repair, "repair", "Repair or search"), (Kind::Share, "share", "Export and share")];
    pub fn name(self) -> &'static str { Self::ALL.iter().find(|k| k.0 == self).unwrap().1 }
}

#[derive(Clone, Copy, PartialEq)]
enum Form { Place, Option, Flag }
#[derive(Clone, Copy, PartialEq)]
enum Value_ { Text, Number, Index, IndexOrAll, List, Object }

/// One argument. One that goes by its place can be either of two, as in `glb|recipe`.
#[derive(Clone, Copy)]
pub struct Arg { pub name: &'static str, pub val: &'static str, pub does: &'static str, pub needed: bool, form: Form, holds: Value_, /// Why it is only in the command line.
    pub cli_only: &'static str }
const fn arg(name: &'static str, val: &'static str, does: &'static str, form: Form, holds: Value_) -> Arg { Arg { name, val, does, needed: false, form, holds, cli_only: "" } }
const fn pos(name: &'static str, val: &'static str, does: &'static str) -> Arg { arg(name, val, does, Form::Place, Value_::Text) }
const fn opt(name: &'static str, val: &'static str, does: &'static str) -> Arg { arg(name, val, does, Form::Option, Value_::Text) }
const fn num(name: &'static str, val: &'static str, does: &'static str) -> Arg { arg(name, val, does, Form::Option, Value_::Number) }
const fn index(name: &'static str, val: &'static str, does: &'static str) -> Arg { arg(name, val, does, Form::Option, Value_::Index) }
const fn flag(name: &'static str, does: &'static str) -> Arg { arg(name, "", does, Form::Flag, Value_::Text) }
impl Arg {
    const fn need(self) -> Arg { Arg { needed: true, ..self } }
    /// Goes by its place.
    const fn at(self) -> Arg { Arg { form: Form::Place, ..self } }
    /// Can be given more than once.
    const fn many(self) -> Arg { Arg { holds: Value_::List, ..self } }
    const fn or_all(self) -> Arg { Arg { holds: Value_::IndexOrAll, ..self } }
    const fn object(self) -> Arg { Arg { holds: Value_::Object, ..self } }
    /// Takes every place that is left.
    const fn rest(self) -> Arg { Arg { holds: Value_::List, ..self } }
    const fn cli(self, why: &'static str) -> Arg { Arg { cli_only: why, ..self } }
    pub fn placed(&self) -> bool { self.form == Form::Place }
    /// `RECIPE` or `--clip NAME`.
    fn shown(&self) -> String {
        let more = if self.holds == Value_::List { " ..." } else { "" };
        match self.form { Form::Place => format!("{}{more}", self.val), Form::Option => format!("--{} {}{more}", self.name, self.val), Form::Flag => format!("--{}", self.name) }
    }
    /// Common value constraints for both the CLI and MCP's textual values.
    fn value_problem(&self, s: &str) -> Option<&'static str> {
        match self.holds {
            Value_::Number if !s.parse::<f64>().is_ok_and(f64::is_finite) => Some("a number (finite)"),
            Value_::Number if self.name == "ao-rays" && s.parse::<f64>().is_ok_and(|n| n < 1.0) => Some("a number at least 1"),
            Value_::Index if index_value(s).is_none() => Some("a nonnegative whole number"),
            Value_::IndexOrAll if s != "all" && index_value(s).is_none() => Some("a nonnegative whole number or all"),
            _ => None,
        }
    }
    /// Technical value contract used for input refusals, independently of the explanatory sentence.
    fn allowed(&self) -> Value {
        if self.form == Form::Flag { return json!({"type":"boolean"}); }
        if let Some(c)=self.choices() { return json!({"enum":c}); }
        match self.holds {
            Value_::Number if self.name=="ao-rays" => json!({"type":"number","minimum":1}),
            Value_::Number => json!({"type":"number"}),
            Value_::Index => json!({"type":"integer","minimum":0,"maximum":usize::MAX}),
            Value_::IndexOrAll => json!({"anyOf":[{"type":"integer","minimum":0,"maximum":usize::MAX},{"const":"all"}]}),
            Value_::Text => json!({"type":"string"}),
            Value_::Object => json!({"type":"object"}),
            Value_::List => json!({"anyOf":[{"type":"string"},{"type":"array","items":{"type":"string"}}]}),
        }
    }
    fn refusal(&self, id:&str, path: String, message:String, received:Option<Value>) -> anyhow::Error {
        Diagnostic::error("argument.invalidValue",id,path,message,received,self.allowed()).into()
    }
    /// The value of an MCP argument as words of a command line. One of another type, or one that would be read as an option, is refused.
    fn take(&self, v: &Value, key:&str) -> Result<Vec<String>> {
        let wrong = |what: &str| self.refusal("MCP",format!("/{}",gb_core::diagnostic::pointer(key)),format!("{} must be {what}, got {v}", under(self.name).replace('|', " or ")),Some(v.clone()));
        let one = |v: &Value| -> Result<String> {
            let s = match v {
                Value::String(s) => s.clone(),
                // A whole number is written as one, for a command that counts with it.
                Value::Number(n) => n.as_f64().filter(|n| n.fract() == 0.0 && n.abs() < 1e15).map_or(n.to_string(), |n| format!("{n:.0}")),
                _ => return Err(wrong("text")),
            };
            if s.starts_with("--") { return Err(wrong("a value, and not start with --")); }
            if let Some(c) = self.choices() { if !c.contains(&s.as_str()) { return Err(wrong(&format!("one of {}", c.join(", ")))); } }
            Ok(s)
        };
        match (self.holds, v) {
            (Value_::List, Value::Array(l)) if l.iter().all(Value::is_string) => l.iter().map(one).collect(),
            (Value_::Number | Value_::Index | Value_::IndexOrAll, _) => {
                let s = one(v).map_err(|_| wrong(self.value_problem("").unwrap()))?;
                if let Some(problem) = self.value_problem(&s) { Err(wrong(problem)) } else { Ok(vec![s]) }
            }
            (Value_::Object, Value::Object(_)) => Ok(vec![v.to_string()]),
            (Value_::Object, _) => Err(wrong("an object")),
            (Value_::List, _) => Ok(vec![one(v).map_err(|e| if v.is_string() { e } else { wrong("text, or a list of texts") })?]),
            (Value_::Text, _) => Ok(vec![one(v)?]),
        }
    }
    /// The words it can be, when those are all there is.
    fn choices(&self) -> Option<Vec<&'static str>> {
        (self.val.contains('|') && self.val.bytes().all(|c| c.is_ascii_lowercase() || c == b'|' || c == b'-')).then(|| self.val.split('|').collect())
    }
}

/// Preserve invalid/nonfinite CLI spellings instead of serializing them as null.
pub(crate) fn numeric_token(raw: &str) -> Value {
    raw.parse::<f64>().ok().filter(|n|n.is_finite()).map_or_else(||json!(raw), |n|json!(n))
}

/// An exactly whole, nonnegative index in the addressable range. Accept
/// integral decimal/exponent spellings (e.g. 1.0 or 1e0) without a float cast
/// that could round a fractional index to a different level.
pub(crate) fn index_value(raw: &str) -> Option<usize> {
    if let Ok(n) = raw.parse::<usize>() { return Some(n); }
    let (negative, s) = if let Some(s) = raw.strip_prefix('-') { (true, s) } else { (false, raw.strip_prefix('+').unwrap_or(raw)) };
    let (mantissa, exponent) = s.split_once(['e', 'E']).unwrap_or((s, "0"));
    let e_digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
    if e_digits.is_empty() || !e_digits.bytes().all(|c| c.is_ascii_digit()) { return None; }
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty() && fraction.is_empty() || !whole.bytes().chain(fraction.bytes()).all(|c| c.is_ascii_digit()) { return None; }
    let digits = [whole, fraction].concat();
    let significant = digits.trim_start_matches('0');
    if significant.is_empty() { return Some(0); }
    if negative { return None; }
    let core = significant.trim_end_matches('0');
    let shift = exponent.parse::<i64>().ok()?
        .checked_sub(i64::try_from(fraction.len()).ok()?)?
        .checked_add(i64::try_from(significant.len() - core.len()).ok()?)?;
    let factor = 10usize.checked_pow(u32::try_from(shift).ok()?)?;
    core.parse::<usize>().ok()?.checked_mul(factor)
}

/// What running something changes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Writes { Nothing, Files, Project, Recipe }
impl Writes {
    pub fn name(self) -> &'static str { match self { Writes::Nothing => "nothing", Writes::Files => "files", Writes::Project => "project", Writes::Recipe => "recipe" } }
    pub fn says(self) -> &'static str {
        match self { Writes::Nothing => "changes nothing", Writes::Files => "writes files, and leaves the recipe as it is", Writes::Project => "changes what the project has saved", Writes::Recipe => "replaces the recipe you give it" }
    }
}

/// One thing to use an action for: what to run, what that does, and the words for the problem it solves.
#[derive(Clone, Copy)]
pub struct Way { pub run: &'static str, pub does: &'static str, pub words: &'static str,
    /// Where these are not as for the action.
    writes: Option<Writes>, time: &'static str, needs: &'static str }
impl Way {
    const fn writes(self, w: Writes) -> Way { Way { writes: Some(w), ..self } }
    const fn takes(self, time: &'static str) -> Way { Way { time, ..self } }
    const fn needs(self, needs: &'static str) -> Way { Way { needs, ..self } }
}

pub struct Action {
    pub name: &'static str,
    pub does: &'static str,
    pub kind: Kind,
    /// What it takes, and what comes back.
    pub reads: &'static str,
    pub gives: &'static str,
    pub writes: Writes,
    pub time: &'static str,
    pub limits: &'static str,
    /// What has to be installed.
    pub needs: &'static str,
    args: &'static [&'static [Arg]],
    /// One of these is needed.
    either: &'static [&'static str],
    /// How to choose between them, for whoever named none.
    which: &'static str,
    /// Why it isn't an MCP tool.
    pub user_only: &'static str,
    pub ways: &'static [Way],
}

impl Action {
    pub fn command(&self) -> &'static str { self.name.split(' ').next().unwrap() }
    pub fn way_writes(&self, w: &Way) -> Writes { w.writes.unwrap_or(self.writes) }
    pub fn way_time(&self, w: &Way) -> &'static str { if w.time.is_empty() { self.time } else { w.time } }
    pub fn way_needs(&self, w: &Way) -> &'static str { if w.needs.is_empty() { self.needs } else { w.needs } }
    /// The second word: `mend` of `motion mend`.
    pub fn act(&self) -> Option<&'static str> { self.name.split_once(' ').map(|n| n.1) }
    pub fn args(&self) -> impl Iterator<Item = &'static Arg> {
        let all: Vec<&'static Arg> = self.args.iter().flat_map(|a| a.iter()).collect();
        // The first of two of one name says what it means here.
        let mut seen = vec![];
        all.into_iter().filter(move |a| { let new = !seen.contains(&a.name); seen.push(a.name); new })
    }
    pub fn synopsis(&self) -> String {
        let mut out = vec![self.name.to_string()];
        let either: Vec<&Arg> = self.args().filter(|a| self.either.contains(&a.name)).collect();
        let one_of = || format!("({})", either.iter().map(|a| a.shown()).collect::<Vec<_>>().join(" | "));
        let mut told = false;
        for a in self.args().filter(|a| a.placed()).chain(self.args().filter(|a| !a.placed() && a.needed)).chain(self.args().filter(|a| !a.placed() && !a.needed)) {
            if self.either.contains(&a.name) { if !told { out.push(one_of()); told = true; } continue; }
            out.push(if a.needed { a.shown() } else { format!("[{}]", a.shown()) });
        }
        // Put before the first thing that can be left out.
        if told { let one = one_of(); out.retain(|o| *o != one); let at = out.iter().position(|o| o.starts_with('[')).unwrap_or(out.len()); out.insert(at, one); }
        out.join(" ")
    }
    /// What is needed, in words, by the names an MCP tool gives it.
    fn wants(&self) -> String {
        let mut out: Vec<String> = self.args().filter(|a| a.needed).map(|a| under(a.name).replace('|', " or ")).collect();
        if !self.either.is_empty() { out.push(self.either.iter().map(|e| under(e)).collect::<Vec<_>>().join(" or ")); }
        out.join(", ")
    }
}

fn under(name: &str) -> String { name.replace('-', "_") }

/// The commands, each once.
pub fn commands() -> Vec<&'static str> {
    let mut out: Vec<&str> = vec![];
    for a in ACTIONS { if !out.contains(&a.command()) { out.push(a.command()); } }
    out
}
fn of(command: &str) -> Vec<&'static Action> { ACTIONS.iter().filter(|a| a.command() == command).collect() }

/// The action that some words start with, and how many words that took.
pub fn action(words: &[&str]) -> Option<(&'static Action, usize)> {
    ACTIONS.iter().map(|a| (a, a.name.split(' ').count())).find(|(a, n)| words.len() >= *n && words[..*n].iter().copied().eq(a.name.split(' ')))
}

/// Text that goes on under itself, from a column.
fn wrap(text: &str, first: usize, at: usize, wide: usize) -> String {
    let (mut out, mut col) = (String::new(), first);
    for word in text.split(' ') {
        if col > at && col + 1 + word.len() > wide { out += &format!("\n{}", " ".repeat(at)); col = at; } else if !out.is_empty() { out.push(' '); col += 1; }
        out += word;
        col += word.len();
    }
    out
}

/// Every command, by what it is for.
pub fn usage() -> String {
    let mut out = String::from("usage: globberator <command> [args]\n\n  globberator find WORDS          discover commands and fields\n  globberator help COMMAND [SECTION]  what one command takes\n  globberator describe --field PATH  exact recipe field facts\n  globberator skills              optional skills\n");
    for (kind, _, title) in Kind::ALL {
        out += &format!("\n{title}\n");
        for a in ACTIONS.iter().filter(|a| a.kind == kind) { out += &format!("  {}\n      {}\n", wrap(&a.synopsis(), 2, 8, 118), wrap(a.does, 6, 6, 118)); }
    }
    out + &format!("\nviews: {} part:UID joint:BONE", gb_render::VIEWS.join(" "))
}

/// Help for the words after `help`: one action, a command with several, or everything.
pub fn help(words: &[&str]) -> Result<String> {
    if words.is_empty() { return Ok(usage()); }
    if let Some((a, n)) = action(words) {
        let mut sections = file_help(a.name);
        if let Some(text) = result_help(a.name) { sections.push(("results", text)); }
        return help_action(a, &words[n..], sections);
    }
    let all = of(words[0]);
    if all.is_empty() || words.len() > 1 { return Err(unknown_error(words)); }
    let mut out = format!("globberator {} ACTION\n\n", words[0]);
    for a in &all { out += &format!("  {:<20} {}\n", a.name, a.does); }
    Ok(out + &format!("\nglobberator help {} says what one takes\n", all[0].name))
}

/// A parser can supply concise file fields and (if needed) additional sections.
/// This is still the ordinary command help; no files are opened.
fn file_help(command: &str) -> Vec<(&'static str, String)> {
    // Parser-owned accessors, joined here rather than a second field schema.
    type Reader = fn(&str) -> Vec<(&'static str, String)>;
    let readers: &[Reader] = &[
        crate::capture_observations::file_help,
        crate::rig_pose::file_help,
        crate::reach::file_help,
        crate::rig_fit::file_help,
        crate::optimize::file_help,
        crate::resolve::file_help,
        crate::study::file_help,
        crate::silhouette::file_help,
        crate::reference::file_help,
        crate::ops::file_help,
    ];
    readers.iter().flat_map(|read| read(command)).collect()
}

// Report meanings belong to their producer modules; help joins the selected command's facts.
type ResultFact = (&'static str, &'static str);
type ResultReader = fn(&str) -> &'static [ResultFact];
const RESULT_READERS: &[ResultReader] = &[
    crate::pipeline::result_facts,
    crate::validate::result_facts,
    crate::deformations::result_facts,
    crate::keep::result_facts,
    crate::try_edit::result_facts,
    crate::connections::result_facts,
    gb_rig::mass::result_facts,
    crate::rig_inspect::result_facts,
    crate::rig_pose::result_facts,
    crate::rig_fit::result_facts,
    crate::reach::result_facts,
    crate::resolve::result_facts,
    crate::reference::result_facts,
    crate::silhouette::result_facts,
    crate::landmark_fit::result_facts,
    crate::study::result_facts,
    crate::touches::result_facts,
    crate::touches::balance::result_facts,
    crate::motion_audit::result_facts,
    crate::touches::clear::result_facts,
    crate::touches::fluid::result_facts,
    crate::touches::mend::result_facts,
    crate::touches::swing::result_facts,
];

fn result_facts(command: &str) -> Vec<ResultFact> {
    let mut facts: Vec<_> = RESULT_READERS.iter().flat_map(|read| read(command).iter().copied()).collect();
    facts.sort_by_key(|f| f.0);
    facts
}

fn result_help(command: &str) -> Option<String> {
    let facts = result_facts(command);
    if facts.is_empty() { return None; }
    let mut out = format!("{command} report fields and units:\n");
    for (name, meaning) in facts { out += &format!("{name}: {meaning}\n"); }
    if command == "try" { out += "\nPreview behavior: Coarse voxel: twice base; shared comparison camera. One-shots include the end, loops omit the duplicate. Paths follow bones (up to six; dots at 1/30 s). Empty independent coarse clay may retry at base resolution, except explicit --fine/--voxel. --watch reuses geometry for motion-only edits. --show stretch/overlap/floor with --clip --frames draws a series; exclusive with --time. World cameras fixed; joint:BONE follows its actual pose. Detailed overlap may take seconds for eight frames. Image/sheet limit: 50,331,648 pixels.\n"; }
    Some(out)
}

/// Additional command contracts that describe what the tool actually measures or writes.
fn technical_help(command: &str) -> &'static str {
    match command {
        "try" => "Coarse colored preview; --show stretch/overlap/floor with explicit --clip --frames draws a moving overlay. --time and --frames are exclusive.",
        "render" => "--show measures the selected recipe preview or actual GLB detail level, not all levels. With --clip and no --time or --frames it selects a worst sampled moment. Stretch, overlap and floor support evenly spaced --frames with --clip, one fixed color scale; ordinary views use a fixed world camera, joint:BONE follows the actual joint's translation and rotation; --time and --frames are mutually exclusive. Detailed overlap can take several seconds for eight frames. --show is not combined with --bone or --wire. Picture limit: 50,331,648 pixels per image (contact sheet also bounded).",
        "video" => "Picture limit: 50,331,648 pixels per image/frame.",
        "validate" => "Inspects an existing file without writing. Structural validation includes format, decoded accessors, finite values, indices and weights. Native drawing/playback support is separately reported. --clips lists explicitly required clip names; no clip requirement is inferred. An invalid file or an unreadable required clip returns a failure status with the report.",
        "lod review" => "Difference images mark absent silhouette red, excess blue and shared gray. Up to eight levels and eight times, distinct side/front/top views, 128–1200 pixels per axis. No automatic cross-file alignment; named joint transforms provide authored pose alignment.",
        "anatomy validate" => "Measures grounded dense rest geometry in recipe units, before export scale. Legacy ratios use trunk Z span; null or ambiguous evidence is not zero. Limb spans use measured joint heads/lengths without tips or girdles.",
        "rig optimize" => "Volume normalized by smaller side joint volume; folds are reversed-normal area fraction; stretch is area-weighted RMS relative edge length.",
        "study" => "Viewer angles are measured downward toward the right. Draft is an approximation.",
        "reference compare" => "Region labels are optional.",
        "motion balance" => "Standing support is within 1% of height. Forces (N) and moments (Nm) are averaged estimates; effective support can include feet down during the averaging window.",
        "rig mass" => "Own and descendant mass are distinct; inertia order xx yy zz xy yz zx. Open surfaces are excluded, overlaps counted once. Material declarations affect mass estimates, not the build.",
        "motion clear" => "Candidate measurement uses sampled full clay, not continuous clearance. First/last pose preserved unless --ends free; ease may extend outside from/to. Input unchanged; null clearance is unmeasured, not success.",
        "motion mend" => "Named bone form uses follow shapes; between-parts mode uses a clip shape. Same id replaces its earlier shape. Measurements sample times/levels, not continuous clearance.",
        "kept" => "Same inputs reuse the saved export by identity. Restore copies exact recipe bytes; deliver copies exact saved files without rebuilding.",
        "preset derive" => "A user-authored reusable fragment, not a bundled preset: local-part, limb, clip or component. Project-local copies record provenance.",
        "preset apply" => "Copies into a self-contained recipe; matching --uid replaces. Explicit remapping uses exact IDs.",
        "preset update" => "Three-way comparison: own, offered and both; model wins conflicts. Placement is not offered.",
        "preset sample" => "Component inputs specify target JSON pointers, units (recipe|ratio|deg|count), range and value. Samples low/middle/high; declared membrane and connection requirements are measured at every detail level. Tested range is advisory.",
        _ => "",
    }
}

fn help_action(a: &Action, tail: &[&str], sections: Vec<(&'static str, String)>) -> Result<String> {
    if !tail.is_empty() {
        if tail.len() == 1 {
            if let Some((_, text)) = sections.iter().find(|s| !s.0.is_empty() && s.0 == tail[0]) {
                return Ok(text.clone());
            }
        }
        let topics = sections.iter().filter_map(|(name, _)| (!name.is_empty()).then_some(*name)).collect::<Vec<_>>();
        let message=if topics.is_empty(){format!("no help section {:?} for {}. Try globberator help {}",tail.join(" "),a.name,a.name)}else{format!("no help section {:?} for {}. Sections: {}. Try globberator help {} {}",tail.join(" "),a.name,topics.join(", "),a.name,topics[0])};
        return Err(Diagnostic::error("help.unknownSection",a.name,"section",message,Some(json!(tail.join(" "))),json!({"enum":topics})).into());
    }
    let mut out = help_one(a);
    let facts = technical_help(a.name);
    if !facts.is_empty() { out += &format!("\n{facts}\n"); }
    if let Some((_, text)) = sections.iter().find(|s| s.0.is_empty()) {
        out += "\n";
        out += text.trim_end();
        out.push('\n');
    }
    for (name, _) in sections.iter().filter(|s| !s.0.is_empty()) {
        if *name == "results" {
            out += &format!("  globberator help {} results  (report fields and units)\n", a.name);
        } else {
            out += &format!("  globberator help {} {}\n", a.name, name);
        }
    }
    Ok(out)
}

fn help_one(a: &Action) -> String {
    let mut out = format!("{}\n\n  globberator {}\n", a.does, wrap(&a.synopsis(), 14, 6, 100));
    let left: Vec<(String, &Arg)> = a.args().map(|x| (x.shown(), x)).collect();
    let wide = left.iter().map(|l| l.0.len()).max().unwrap_or(0).min(28);
    if !left.is_empty() { out.push('\n'); }
    for (l, x) in &left {
        let need = if x.needed { " (needed)" } else if a.either.contains(&x.name) { " (one of these is needed)" } else { "" };
        let only = if x.cli_only.is_empty() { String::new() } else { format!(". Only in the command line: {}", x.cli_only) };
        let gap = if l.len() > wide { format!("\n{}", " ".repeat(wide + 4)) } else { " ".repeat(wide + 2 - l.len()) };
        out += &format!("  {l}{gap}{}\n", wrap(&format!("{}{need}{only}", x.does), wide + 4, wide + 4, 118));
    }
    out += &format!("\nTakes {}. Gives {}. It {}. Time: {}.\n", a.reads, a.gives, a.writes.says(), a.time);
    if !a.limits.is_empty() { out += &format!("Limits: {}.\n", a.limits); }
    if !a.needs.is_empty() { out += &format!("Needs {} installed.\n", a.needs); }
    if !a.user_only.is_empty() { out += &format!("Not an MCP tool: {}.\n", a.user_only); }
    // Operation-specific effects are facts, not filled input examples.
    for w in a.ways {
        if a.way_writes(w) == a.writes && a.way_time(w) == a.time && a.way_needs(w) == a.needs { continue; }
        out += &format!("\n{}:", way_syntax(a, w.run));
        if a.way_writes(w) != a.writes { out += &format!(" It {}.", a.way_writes(w).says()); }
        if a.way_time(w) != a.time { out += &format!(" Time: {}.", a.way_time(w)); }
        if a.way_needs(w) != a.needs { out += &format!(" Needs {}.", a.way_needs(w)); }
        out.push('\n');
    }
    out
}

/// What to say about a command or an action that isn't there.
const RETIRED_CHECK: &str = "check has been removed. Use validate --glb FILE for file integrity, try or render --show stretch|overlap|floor|pieces for visual measures, motion touch for selected contacts, or motion audit for motion evidence.";
const RETIRED_INSPECT: &str = "inspect has been removed. Use try or render --show stretch|overlap|floor|pieces for visual measures, or motion touch --between A,B --out DIR for a selected contact. Use video for playback.";
const RETIRED_KIND: &str = "find --kind check has been removed. Use --kind measure or --kind look, or omit --kind.";

fn retired_option(command: &str, name: &str) -> Option<&'static str> {
    match (command,name) {
        ("build"|"keep","check") => Some("--check has been removed. File integrity is automatic; use try or render --show, motion touch or motion audit for visual and motion evidence."),
        ("keep"|"kept","wait") => Some("--wait has been removed. keep saves the export directly; kept reports the artifact identity and availability."),
        ("kept","override") => Some("--override has been removed. kept delivers the exact saved artifact; no quality verdict is recorded."),
        _ => None,
    }
}

fn retired_mcp_options(action: &Action, args: &Value) -> Result<()> {
    for name in ["check","wait","override"] {
        if args.get(name).is_some_and(|v| !v.is_null()) {
            if let Some(message) = retired_option(action.name,name) { return Err(Diagnostic::error("argument.retired",action.name,format!("/{}",name),message,args.get(name).cloned(),json!({"not":{}})).into()); }
        }
    }
    if action.name=="find" && args["kind"]=="check" { return Err(Diagnostic::error("argument.retired",action.name,"/kind",RETIRED_KIND,Some(json!("check")),json!({"enum":["start","look","measure","edit","repair","share"]})).into()); }
    Ok(())
}

fn unknown(words: &[&str]) -> String {
    match words[0] {
        "check" => return RETIRED_CHECK.to_owned(),
        "inspect" => return RETIRED_INSPECT.to_owned(),
        _ => {}
    }
    let all = of(words[0]);
    if all.is_empty() {
        // A slip of the keys, or a word for what it does.
        let slip = commands().into_iter().map(|c| (apart(words[0], c), c)).min().filter(|(n, c)| *n <= 2 && c.len() > 3);
        if let Some((_, c)) = slip { return format!("unknown command {:?}. Perhaps {c}. globberator help lists every command", words[0]); }
        let near: Vec<String> = find::rows(words.join(" ").as_str(), 3, None, None).iter().filter_map(|r| r["action"].as_str().map(String::from)).collect();
        let near = if near.is_empty() { String::new() } else { format!(" Perhaps {}.", near.join(", ")) };
        return format!("unknown command {:?}.{near} globberator find WORDS finds the tool for a task, and globberator help lists every command", words[0]);
    }
    let acts = all.iter().filter_map(|a| a.act()).collect::<Vec<_>>().join(", ");
    match words.get(1) { Some(w) if !acts.is_empty() => format!("{} has no action {w:?}. It has {acts}", words[0]), None if !acts.is_empty() => format!("{} needs an action: {acts}", words[0]), _ => format!("no help for {:?}. Try globberator help {}", words.join(" "), words[0]) }
}

fn unknown_error(words:&[&str])->anyhow::Error {
    let name=words[0];
    let all=of(name);
    let retired=matches!(name,"check"|"inspect");
    let (code,path,received,allowed)=if retired {
        ("command.retired","command",Some(json!(name)),json!({"not":{}}))
    }else if all.is_empty(){
        ("command.unknown","command",Some(json!(name)),json!({"enum":commands()}))
    }else{
        let acts=all.iter().filter_map(|a|a.act()).collect::<Vec<_>>();
        (if words.get(1).is_some(){"command.unknownAction"}else{"command.missingAction"},"action",words.get(1).map(|s|json!(s)),json!({"enum":acts}))
    };
    Diagnostic::error(code,name,path,unknown(words),received,allowed).into()
}

/// How many letters are added, left out or changed between two words.
fn apart(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.chars().count()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.chars().enumerate() { let here = (last + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1); last = std::mem::replace(&mut row[j + 1], here); }
    }
    row[b.chars().count()]
}

/// For the engine itself, and not in the help.
const QUIET: [Arg; 2] = [
    num("ao-rays", "N", "ambient occlusion samples"),
    // Read solely to emit the migration error, not allowed by quiet_arg.
    flag("root-motion", "removed automatic gait option"),
];
fn quiet_arg(a: &Action, name: &str) -> Option<&'static Arg> {
    QUIET.iter().find(|x| name == x.name && match x.name {
        "ao-rays" => matches!(a.name, "build" | "keep"),
        _ => false,
    })
}
fn option_arg(a: &Action, name: &str) -> Option<&'static Arg> {
    a.args().find(|x| !x.placed() && x.name == name).or_else(|| quiet_arg(a, name))
}

/// Refuse an action that isn't there, an option it doesn't take, malformed
/// options it does take, and an action that lacks what it needs.
pub fn accept(argv: &[String]) -> Result<()> {
    if argv.is_empty() { bail!("{}", usage()); }
    if of(&argv[0]).is_empty() { return Err(unknown_error(&argv.iter().map(String::as_str).collect::<Vec<_>>())); }
    let a = Args::parse(&argv[1..]);
    let (action, taken) = command_action(argv[0].as_str(), &a)?;
    known_args(action, &a)?;
    typed_args(action, taken, &a)?;
    field_mode(action, &a)?;
    if matches!(action.name, "try" | "render") { crate::cmd::show_args(action.name, &a)?; }
    needs(action, taken, &a)
}

/// Field lookup is a standalone choice, including on the MCP route before
/// explicitly supplied paths are checked.
fn field_mode(action: &Action, a: &Args) -> Result<()> {
    if action.name == "describe" && a.get("field").is_some()
        && !(a.pos.is_empty() && a.kv.len()==1 && a.all("field").len()==1 && a.flags.is_empty()) {
        return Err(Diagnostic::error("field.exclusive","describe","--field","describe --field PATH on its own; do not combine it with a recipe or another describe option",Some(json!({"positional":a.pos,"options":a.kv,"flags":a.flags})),json!({"options":["--field"],"maxOccurrences":1,"positional":0})).into());
    }
    Ok(())
}

fn command_action(cmd: &str, a: &Args) -> Result<(&'static Action, usize)> {
    let mut words = vec![cmd];
    words.extend(a.pos.first().map(String::as_str));
    action(&words).ok_or_else(||unknown_error(&words))
}

#[cfg(test)]
pub(crate) fn known(argv: &[String]) -> Result<()> {
    let Some((cmd, rest)) = argv.split_first().filter(|a| !of(a.0).is_empty()) else { return Ok(()) };
    let a = Args::parse(rest);
    let (action, _) = command_action(cmd, &a)?;
    known_args(action, &a)
}

pub(crate) const REMOVED_ROOT_MOTION: &str = "--root-motion was removed with the automatic gait generator; author /motion/clips/NAME/rootMotion (globberator describe --field motion.clips.rootMotion). Explicit rootMotion is always exported.";

fn known_args(action: &Action, a: &Args) -> Result<()> {
    for name in a.kv.keys().chain(&a.flags) {
        if let Some(message) = retired_option(action.name,name) { return Err(Diagnostic::error("argument.retired",action.name,format!("--{name}"),message,a.get(name).map(|v|json!(v)).or_else(||a.flag(name).then(||json!(true))),json!({"not":{}})).into()); }
    }
    if action.name=="find" && a.get("kind")==Some("check") { return Err(Diagnostic::error("argument.retired",action.name,"--kind",RETIRED_KIND,Some(json!("check")),json!({"enum":["start","look","measure","edit","repair","share"]})).into()); }
    if a.flag("root-motion") || a.get("root-motion").is_some() { return Err(Diagnostic::error("argument.retired",action.name,"--root-motion",REMOVED_ROOT_MOTION,a.get("root-motion").map(|v|json!(v)).or_else(||a.flag("root-motion").then(||json!(true))),json!({"not":{}})).into()); }
    if let Some(o) = a.kv.keys().chain(&a.flags).find(|o| option_arg(action, o).is_none()) {
        let mut takes: Vec<&str> = action.args().filter(|x| !x.placed()).map(|x| x.name).collect();
        takes.sort_unstable();
        return Err(Diagnostic::error("argument.unknown",action.name,format!("--{o}"),format!("{} has no option --{o}. It takes {}",action.name,if takes.is_empty(){"none".into()}else{takes.iter().map(|t|format!("--{t}")).collect::<Vec<_>>().join(", ")}),Some(json!(o)),json!({"enum":takes})).into());
    }
    Ok(())
}

fn typed_args(action: &Action, taken: usize, a: &Args) -> Result<()> {
    // Validate every occurrence, not just the last: a missing or extra
    // value must not disappear behind another copy of the same option.
    for name in &a.flags {
        let x = option_arg(action, name).unwrap(); // known_args just checked
        if x.form != Form::Flag {
            return Err(x.refusal(action.name,format!("--{name}"),format!("--{name} needs a value ({})",x.val),None));
        }
    }
    for (name, values) in &a.kv {
        let x = option_arg(action, name).unwrap();
        if x.form == Form::Flag {
            return Err(x.refusal(action.name,format!("--{name}"),format!("--{name} takes no value (got {:?})",values[0]),Some(json!(values[0]))));
        }
        for s in values {
            if let Some(problem) = x.value_problem(s) {
                return Err(x.refusal(action.name,format!("--{name}"),format!("--{name} needs {problem}, got {s:?}"),Some(json!(s))));
            }
            // Check every supplied spelling before loading a recipe/GLB or
            // starting a renderer. Named close-ups use the same grammar as try.
            match (action.name, name.as_str()) {
                ("render", "views") => {
                    for view in s.split(',').filter(|v| !v.is_empty()) { crate::render::validate_view(view, "render")?; }
                }
                ("video", "view") => crate::render::validate_view(s, "video")?,
                _ => {}
            }
        }
    }
    for (x, s) in action.args().filter(|x| x.placed()).zip(a.pos.iter().skip(taken - 1)) {
        if let Some(problem) = x.value_problem(s) { return Err(x.refusal(action.name,x.name.to_string(),format!("{} needs {problem}, got {s:?}",x.val),Some(json!(s)))); }
    }
    Ok(())
}

fn needs(action: &Action, taken: usize, a: &Args) -> Result<()> {
    let given = a.pos.len() + 1 - taken;
    let has = |name: &str| a.get(name).is_some() || a.flag(name);
    let mut which = "";
    let missing_args=action.args().filter(|x|x.placed()&&x.needed).skip(given)
        .chain(action.args().filter(|x|!x.placed()&&x.needed&&a.get(x.name).is_none())).collect::<Vec<_>>();
    let key=|x:&Arg| if x.placed(){x.name.to_owned()}else{format!("--{}",x.name)};
    let required=missing_args.iter().map(|x|key(x)).collect::<Vec<_>>();
    let mut missing=missing_args.iter().map(|x|x.shown()).collect::<Vec<_>>();
    let mut alternatives=vec![];
    if !action.either.is_empty() && !action.args().any(|x| action.either.contains(&x.name) && if x.placed() { given > 0 } else { has(x.name) }) {
        let opts=action.args().filter(|x|action.either.contains(&x.name)).collect::<Vec<_>>();
        missing.push(opts.iter().map(|x|x.shown()).collect::<Vec<_>>().join(" or "));
        alternatives=opts.iter().map(|x|json!({"required":[key(x)]})).collect();
        which=action.which;
    }
    if missing.is_empty(){return Ok(());}
    let path=if required.len()==1&&alternatives.is_empty(){required[0].clone()}else{"arguments".into()};
    let mut allowed=json!({"required":required});
    if !alternatives.is_empty(){allowed["anyOf"]=json!(alternatives);}
    Err(Diagnostic::error("argument.missing",action.name,path,format!("{} needs {}. {which}{}See globberator help {}",action.name,missing.join(", "),if which.is_empty(){""}else{". "},action.name),None,allowed).into())
}

/// The MCP tools: one for each command, with an `action` where it has several.
pub fn tools() -> Vec<Value> {
    commands().into_iter().filter_map(|c| {
        let all: Vec<&Action> = of(c).into_iter().filter(|a| a.user_only.is_empty()).collect();
        if all.is_empty() { return None; }
        let grouped = all.len() > 1;
        let mut props = Map::new();
        let mut required: Vec<String> = vec![];
        if all[0].act().is_some() {
            let what = all.iter().map(|a| { let w = a.wants(); if w.is_empty() { a.act().unwrap().to_string() } else { format!("{} needs {w}", a.act().unwrap()) } }).collect::<Vec<_>>().join("; ");
            props.insert("action".into(), json!({"type": "string", "enum": all.iter().map(|a| a.act()).collect::<Vec<_>>(), "description": what}));
            if grouped { required.push("action".into()); }
        }
        // Each argument once, with what it means and for which actions.
        let mut names: Vec<&str> = vec![];
        for a in &all { for x in a.args().filter(|x| x.cli_only.is_empty()) { for n in x.name.split('|') { if !names.contains(&n) { names.push(n); } } } }
        for n in names {
            let uses: Vec<(&Action, &Arg)> = all.iter().filter_map(|a| a.args().filter(|x| x.cli_only.is_empty()).find(|x| x.name.split('|').any(|m| m == n)).map(|x| (*a, x))).collect();
            let mut said: Vec<(&str, Vec<&str>)> = vec![];
            for (a, x) in &uses { let act = a.act().unwrap_or(""); match said.iter_mut().find(|s| s.0 == x.does) { Some(s) => s.1.push(act), None => said.push((x.does, vec![act])) } }
            let does = said.iter().map(|(does, acts)| if !grouped || acts.len() == all.len() { does.to_string() } else { format!("{}: {does}", acts.join(", ")) }).collect::<Vec<_>>().join(". ");
            let x = uses[0].1;
            let mut p = match (x.form, x.holds) {
                (Form::Flag, _) => json!({"type": "boolean"}),
                (_, Value_::Index | Value_::IndexOrAll) if uses.iter().any(|u| u.1.holds == Value_::IndexOrAll) =>
                    json!({"anyOf": [{"type": "integer", "minimum": 0}, {"type": "string", "description": "a whole index, or all for touch"}]}),
                (_, Value_::Index | Value_::IndexOrAll) => json!({"type": "integer", "minimum": 0}),
                // A number for one action and a word for another.
                (_, Value_::Number) if uses.iter().any(|u| u.1.holds != Value_::Number) => json!({"type": "string"}),
                (_, Value_::Number) => json!({"type": "number"}),
                (_, Value_::Object) => json!({"type": "object"}),
                _ if uses.iter().all(|u| u.1.holds == Value_::List) => json!({"type": "array", "items": {"type": "string"}}),
                // One action takes several of what another takes one of.
                _ if uses.iter().any(|u| u.1.holds == Value_::List) => json!({"type": ["array", "string"], "items": {"type": "string"}}),
                _ => json!({"type": "string"}),
            };
            let choices = uses[0].1.choices();
            if let Some(c) = &choices { if uses.iter().all(|u| u.1.choices().as_ref() == Some(c)) { p["enum"] = json!(c); } }
            let form = if x.form == Form::Flag || p.get("enum").is_some() || x.val.bytes().all(|c| c.is_ascii_uppercase() || c == b'|' || c == b'_') { String::new() } else { format!(" ({})", x.val) };
            p["description"] = json!(format!("{does}{form}"));
            if uses.len() == all.len() && uses.iter().all(|u| u.1.needed && u.1.name == n) { required.push(under(n)); }
            props.insert(under(n), p);
        }
        let mut does = if grouped { all.iter().map(|a| format!("{}: {}.", a.act().unwrap(), a.does)).collect::<Vec<_>>().join(" ") } else { format!("{}.", all[0].does) };
        for a in &all { if !a.limits.is_empty() && !grouped { does += &format!(" {}.", a.limits); } }
        if !grouped && !all[0].either.is_empty() { does += &format!(" Needs {}.", all[0].wants()); }
        Some(json!({"name": c, "description": does, "inputSchema": {"type": "object", "properties": props, "required": required}}))
    }).collect()
}

/// The action an MCP call is for.
fn called(tool: &str, args: &Value) -> Result<&'static Action> {
    let all = of(tool);
    if all.is_empty() { return Err(unknown_error(&[tool])); }
    let act = args["action"].as_str().or(if all.len() == 1 { all[0].act() } else { None });
    if all[0].act().is_none() { return Ok(all[0]); }
    let words: Vec<&str> = [tool].into_iter().chain(act).collect();
    all.into_iter().find(|a| a.act() == act).ok_or_else(||unknown_error(&words))
}

/// Refuse an MCP call that lacks what its action needs, by the names the tool gives them.
pub fn complete(tool: &str, args: &Value) -> Result<()> {
    let a = called(tool, args)?;
    retired_mcp_options(a,args)?;
    let there = |k: &str| k.split('|').any(|k| args.get(under(k)).is_some_and(|v| !v.is_null() && *v != json!(false)));
    let mut which = "";
    let required=a.args().filter(|x|x.needed&&!there(x.name)).map(|x|under(x.name)).collect::<Vec<_>>();
    let mut missing=required.iter().map(|x|x.replace('|'," or ")).collect::<Vec<_>>();
    let mut alternatives=vec![];
    if !a.either.is_empty()&&!a.either.iter().any(|e|there(e)) {
        missing.push(a.either.iter().map(|e|under(e)).collect::<Vec<_>>().join(" or "));
        alternatives=a.either.iter().map(|e|json!({"required":[under(e)]})).collect();
        which=a.which;
    }
    if missing.is_empty(){return Ok(());}
    let path=if required.len()==1&&alternatives.is_empty(){format!("/{}",gb_core::diagnostic::pointer(&required[0]))}else{"/arguments".into()};
    let mut allowed=json!({"required":required});
    if !alternatives.is_empty(){allowed["anyOf"]=json!(alternatives);}
    Err(Diagnostic::error("argument.missing",a.name,path,format!("{} needs {}. {which}{}The help tool with command {:?} says what it takes",a.name,missing.join(", "),if which.is_empty(){""}else{". "},a.name),None,allowed).into())
}

/// MCP arguments as a command line. What an action doesn't take, or only the user can ask for, is refused.
pub fn to_argv(tool: &str, args: &Value) -> Result<Vec<String>> {
    let a = called(tool, args)?;
    retired_mcp_options(a,args)?;
    if !a.user_only.is_empty() { return Err(Diagnostic::error("command.cliOnly",a.name,"command",format!("{} is not an MCP tool: {}",a.name,a.user_only),Some(json!(a.name)),json!({"transport":"cli"})).into()); }
    let empty = Map::new();
    let given = args.as_object().unwrap_or(&empty);
    if let Some(k)=["root_motion","root-motion"].iter().find(|k|given.get(**k).is_some_and(|v|!v.is_null())) { return Err(Diagnostic::error("argument.retired",a.name,format!("/{}",k),REMOVED_ROOT_MOTION,given.get(*k).cloned(),json!({"not":{}})).into()); }
    let there = |k: &str| given.get(k).filter(|v| !v.is_null() && **v != json!(false));
    let mut argv: Vec<String> = a.name.split(' ').map(String::from).collect();
    let mut used = vec![];
    if a.act().is_some() { used.push("action".to_string()); }
    let mut flags = vec![];
    for x in a.args().filter(|x| x.placed()) {
        if let Some(n) = x.name.split('|').map(under).find(|n| there(n).is_some()) {
            argv.extend(x.take(there(&n).unwrap(),&n)?);
            used.push(n);
        }
    }
    for (k, v) in given {
        if used.contains(k) { continue; }
        let Some(x) = a.args().find(|x| !x.placed() && under(x.name) == *k) else {
            if there(k).is_none() { continue; }
            let allowed=a.args().filter(|x|x.cli_only.is_empty()).flat_map(|x|x.name.split('|').map(under)).collect::<Vec<_>>();
            return Err(Diagnostic::error("argument.unknown",a.name,format!("/{}",gb_core::diagnostic::pointer(k)),format!("{} has no argument {k}. It takes {}",a.name,allowed.join(", ")),Some(json!(k)),json!({"enum":allowed})).into());
        };
        if !x.cli_only.is_empty() { return Err(Diagnostic::error("argument.cliOnly",a.name,format!("/{}",gb_core::diagnostic::pointer(k)),format!("{k} is only in the command line: {}",x.cli_only),Some(v.clone()),json!({"transport":"cli"})).into()); }
        if v.is_null() { continue; }
        if x.form == Form::Flag {
            let Some(on) = v.as_bool() else { return Err(x.refusal(a.name,format!("/{}",gb_core::diagnostic::pointer(k)),format!("{k} must be true or false, got {v}"),Some(v.clone()))); };
            if on { argv.push(format!("--{}", x.name)); flags.push(x.name); }
            continue;
        }
        for s in x.take(v,k)? { argv.extend([format!("--{}", x.name), s]); }
    }
    // What will be read back is what was asked, whatever the values hold.
    let read = Args::parse(&argv[1..]);
    if read.flags != flags || read.kv.keys().any(|k| a.args().any(|x| x.name == k && !x.cli_only.is_empty()) || !given.contains_key(&under(k))) { bail!("{}: these arguments can't be told apart from options", a.name); }
    field_mode(a, &read)?;
    if matches!(a.name, "try" | "render") { crate::cmd::show_args(a.name, &read)?; }
    Ok(argv)
}

/// Preflight explicitly supplied file paths before dispatch. The same guard
/// is used again at I/O, including paths discovered inside asset documents.
pub fn check_mcp_paths(tool: &str, args: &Value) -> Result<()> {
    if !gb_core::file_access::scoped() { return Ok(()); }
    let action = called(tool, args)?;
    let Some(given) = args.as_object() else { return Ok(()) };
    for (key, value) in given {
        let write = match key.as_str() {
            "out" | "deliver" | "project" | "renders" | "diagnose" => true,
            "recipe" => action.name == "kept" && args["restore"] == true,
            "glb" | "file" | "textures" | "bvh" | "c3d" | "ops" | "against" | "shape" | "spec" | "map" | "observations" | "like" | "fit" | "image" | "manifest" | "lock" | "dir" | "preset" | "motion" | "reference" | "references" | "tip" => false,
            _ => continue,
        };
        // Some fields have a non-file alternative, or apply to file-free
        // actions only as a name. to_argv has already checked the schema.
        let check = |s: &str| -> Result<()> {
            if key == "references" && s == "none" || key == "tip" && !s.ends_with(".json") { return Ok(()); }
            gb_core::file_access::path(s, write)?;
            Ok(())
        };
        if let Some(s) = value.as_str() { check(s)?; }
        else if let Some(list) = value.as_array() { for s in list.iter().filter_map(Value::as_str) { check(s)?; } }
    }
    Ok(())
}

/// Show the named input positions and options for a discoverable operation,
/// never the concrete input values in its internal regression command.
fn way_syntax(a: &Action, run: &str) -> String {
    let argv = words(run);
    let given = Args::parse(&argv[a.name.split_whitespace().count()..]);
    let mut syntax = a.name.to_owned();
    for x in a.args().filter(|x| x.placed()).take(given.pos.len()) {
        syntax.push(' ');
        syntax.push_str(&x.shown());
    }
    for x in a.args().filter(|x| !x.placed()) {
        if given.flag(x.name) || given.get(x.name).is_some() {
            syntax.push(' ');
            syntax.push_str(&x.shown());
        }
    }
    syntax
}

/// Why the selected operation is command-line only.
fn cli_only(a: &Action, run: &str) -> Option<&'static str> {
    if !a.user_only.is_empty() { return Some(a.user_only); }
    let given = Args::parse(&words(run));
    a.args().find(|x| !x.cli_only.is_empty() && (given.flag(x.name) || given.get(x.name).is_some())).map(|x| x.cli_only)
}

/// Validate the internal regression command against the MCP schema.
#[cfg(test)]
fn as_call(run: &str) -> Option<Value> {
    let argv = words(run);
    let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let (a, taken) = action(&refs)?;
    if cli_only(a, run).is_some() { return None; }
    let given = Args::parse(&argv[taken..]);
    let mut args = Map::new();
    if let Some(act) = a.act() { args.insert("action".into(), json!(act)); }
    let number = |x: &Arg, s: &str| match (x.holds, s.parse::<f64>()) { (Value_::Number | Value_::Index | Value_::IndexOrAll, Ok(n)) => s.parse::<i64>().map_or(json!(n), |n| json!(n)), (Value_::List, _) => json!([s]), _ => json!(s) };
    let places: Vec<&Arg> = a.args().filter(|x| x.placed()).collect();
    for (i, x) in places.iter().enumerate().take(given.pos.len()) {
        // The last takes what is left, as in `help motion mend`.
        let s = &if i + 1 == places.len() { given.pos[i..].join(" ") } else { given.pos[i].clone() };
        // `GLB|RECIPE` is whichever the example gives.
        let name = if x.name.contains('|') { s.to_lowercase() } else { under(x.name) };
        args.insert(name, number(x, s));
    }
    for (k, v) in &given.kv { let x = a.args().find(|x| x.name == k)?; args.insert(under(k), number(x, v.last()?)); }
    for k in &given.flags { args.insert(under(k), json!(true)); }
    Some(json!({"tool": a.command(), "arguments": args}))
}

/// The words of an example, with a quoted phrase as one.
fn words(run: &str) -> Vec<String> {
    run.split('"').enumerate().flat_map(|(i, s)| if i % 2 == 1 { vec![s.to_string()] } else { s.split_whitespace().map(String::from).collect() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Where commands and their options are read.
    const CODE: &str = include_str!("../cmd.rs");
    fn argv(run: &str) -> Vec<String> { words(run) }
    fn diag(e:anyhow::Error)->Diagnostic{e.downcast::<Diagnostic>().expect("expected typed refusal")}


    /// What the code runs is in the table, and the other way round.
    #[test]
    fn every_command_in_the_code_has_a_row() {
        let body = CODE.split("fn run_command").nth(1).unwrap().split("\n}\n").next().unwrap();
        let mut arms = BTreeSet::new();
        for line in body.lines().filter(|l| l.starts_with("        \"")) {
            for word in line.split("=>").next().unwrap().split(" if ").next().unwrap().split('|') { arms.insert(word.trim().trim_matches('"')); }
        }
        let mut rows: BTreeSet<&str> = commands().into_iter().collect();
        assert!(rows.remove("mcp"));
        assert_eq!(arms, rows);
        // The second words, as the code asks for them.
        let mut acts = BTreeSet::new();
        for by in ["Some(\"", "a.pos[0] == \"", "a.pos[0]==\"", "|p| p == \"", "|x| x == \"", "a.pos == [\""] { for s in body.split(by).skip(1) { acts.insert(s.split('"').next().unwrap()); } }
        let known: BTreeSet<&str> = ACTIONS.iter().filter_map(|a| a.act()).collect();
        for a in &acts { assert!(known.contains(a) || ["bounded", "dense", "off", "all"].contains(a), "{a} has no row"); }
        for a in ACTIONS { if let Some(act) = a.act() { assert!(CODE.contains(&format!("\"{act}\"")), "{} is not in the code", a.name); } }
    }

    /// An option that is read but not in a row could not be asked for, or found.
    #[test]
    fn every_option_the_code_reads_is_in_a_row() {
        let known: BTreeSet<&str> = ACTIONS.iter().flat_map(|a| a.args().map(|x| x.name)).chain(QUIET.iter().map(|x| x.name)).collect();
        for code in [CODE, include_str!("../keep.rs")] {
            for by in ["a.get(\"", "a.flag(\"", "a.num(\"", "a.list(\"", "a.all(\""] {
                for s in code.split(by).skip(1) { let o = s.split('"').next().unwrap(); assert!(known.contains(o), "--{o} is read and in no row"); }
            }
        }
    }

    #[test]
    fn show_and_validate_arguments_are_precise_in_cli_and_mcp() {
        for run in ["try r --show stretch", "try r edit.json --show overlap --between A,B", "try r --show overlap --between A,A",
            "render --glb g --out d --lod 2 --show pieces", "render r --out d --show floor --clip pose --time 0.25",
            "try r --show stretch --clip walk --frames 8", "render --glb g --out d --show overlap --between A,B --clip pose --frames 8",
            "validate --glb g", "validate --glb g --clips idle,walk"] {
            accept(&argv(run)).unwrap_or_else(|e| panic!("{run}: {e}"));
            let call = as_call(run).unwrap();
            complete(call["tool"].as_str().unwrap(), &call["arguments"]).unwrap();
            let actual = to_argv(call["tool"].as_str().unwrap(), &call["arguments"]).unwrap();
            let (a,b) = (Args::parse(&actual), Args::parse(&argv(run)));
            assert_eq!((a.pos, a.kv, a.flags), (b.pos, b.kv, b.flags), "{run}");
        }
        for (run, error) in [
            ("try r --show invalid", "--show"),
            ("try r --time 0.2", "--show"),
            ("render r --out d --show floor --time 1", "--clip"),
            ("render r --out d --show stretch --clip pose --time -1", "--time"),
            ("try r --show overlap --between A", "--between"),
            ("try r --show overlap --between A,,B", "--between"),
            ("try r --show pieces --between A,B", "--between"),
            ("try r --show floor --frames 2", "--clip"),
            ("try r --show stretch --clip pose --frames 3 --time 0.2","--time"),
            ("render r --out d --show pieces --clip pose --frames 2","--frames"),
            ("try r --show floor --clip c --paths root", "--paths"),
            ("try r --show floor --against b", "--against"),
            ("render r --out d --show floor --bone root", "--bone"),
            ("render r --out d --show floor --wire", "--wire"),
            ("render r --out d --show floor --show pieces", "--show"),
        ] {
            let d=diag(accept(&argv(run)).unwrap_err());
            assert_eq!(d.path,error,"{run}");
            assert!(d.code.starts_with("show."),"{d:?}");
        }
        for (name, args) in [("try", json!({"recipe":"r","show":"bad"})),
            ("try", json!({"recipe":"r","time":1})),
            ("try", json!({"recipe":"r","show":"pieces","compare":true})),
            ("render", json!({"glb":"g","out":"d","show":"floor","between":"A,B"})),
            ("render", json!({"glb":"g","out":"d","show":"stretch","clip":"c","time":-1})),
            ("render", json!({"glb":"g","out":"d","show":"overlap","between":"A,B,C"}))] {
            assert!(to_argv(name, &args).is_err(), "{args}");
        }
        let tools = tools();
        for name in ["try","render"] {
            let p = &tools.iter().find(|t|t["name"]==name).unwrap()["inputSchema"]["properties"];
            assert_eq!(p["show"]["enum"], json!(["stretch","overlap","floor","pieces"]));
            assert_eq!(p["time"]["type"], "number");
            assert_eq!(p["between"]["type"], "string");
            let help = help(&[name]).unwrap();
            assert!(help.contains("--show") && help.contains("--time") && help.contains("--between"));
        }
        assert!(tools.iter().any(|t|t["name"]=="validate" && t["inputSchema"]["required"]==json!(["glb"])));
    }

    #[test]
    fn retired_quality_routes_explain_migration_and_are_not_discoverable() {
        for (run,path) in [
            ("check --glb file", "command"),
            ("check recipe --only overlap", "command"),
            ("inspect recipe --out dir", "command"),
            ("build recipe --out dir --check", "--check"),
            ("keep --check dir", "--check"),
            ("keep recipe --wait", "--wait"),
            ("kept recipe --override", "--override"),
            ("kept recipe --wait", "--wait"),
            ("find --kind check", "--kind"),
        ] {
            let d=diag(accept(&argv(run)).unwrap_err());
            assert_eq!(d.path,path,"{run}");assert_eq!(d.code,if path=="command"{"command.retired"}else{"argument.retired"});
        }
        for (tool,args,path) in [
            ("check", json!({"glb":"file"}), "command"),
            ("inspect", json!({"recipe":"r","out":"d"}), "command"),
            ("build", json!({"recipe":"r","out":"d","check":true}), "/check"),
            ("keep", json!({"check":"d"}), "/check"),
            ("kept", json!({"recipe":"r","wait":true}), "/wait"),
            ("kept", json!({"recipe":"r","override":true}), "/override"),
            ("find", json!({"kind":"check"}), "/kind"),
        ] {
            let d=diag(complete(tool,&args).and_then(|_|to_argv(tool,&args)).unwrap_err());
            assert_eq!(d.path,path,"{tool} {args}");assert_eq!(d.code,if path=="command"{"command.retired"}else{"argument.retired"});
        }
        let listed=tools();
        assert!(!listed.iter().any(|t| t["name"]=="check" || t["name"]=="inspect"));
        for (tool, flags) in [("build",&["check"][..]), ("keep",&["check","wait"][..]), ("kept",&["wait","override"][..])] {
            let properties=&listed.iter().find(|t|t["name"]==tool).unwrap()["inputSchema"]["properties"];
            for flag in flags { assert!(properties.get(*flag).is_none()); }
        }
    }

    #[test]
    fn retired_root_motion_is_only_recognized_for_its_migration_error() {
        for run in ["build r --out d --root-motion", "build r --out d --root-motion true",
            "keep r --root-motion"] {
            let e=accept(&argv(run)).unwrap_err();
            let d=e.downcast_ref::<Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),("argument.retired","--root-motion"));
            assert_eq!(d.allowed,json!({"not":{}}));
        }
        let (build, _) = action(&["build"]).unwrap();
        assert!(option_arg(build, "root-motion").is_none());
        assert!(!help(&["build"]).unwrap().contains("--root-motion"));
    }

    #[test]
    fn retired_example_surface_is_not_a_command_option() {
        assert!(accept(&argv("describe --examples")).is_err());
        assert!(!help(&["describe"]).unwrap().contains("--examples"));
        assert!(to_argv("describe", &json!({"examples": true})).is_err());
        let schema = tools().into_iter().find(|t| t["name"] == "describe").unwrap();
        assert!(schema["inputSchema"]["properties"].get("examples").is_none());
    }

    #[test]
    fn public_action_syntax_and_lookup_do_not_publish_filled_inputs() {
        let (a, _) = action(&["build"]).unwrap();
        let syntax = way_syntax(a, "build RECIPE --texture 4096 --texture-padding 4 --out DIR");
        assert_eq!(syntax, "build RECIPE --out DIR --texture PX --texture-padding PX");
        let help = help(&["build"]).unwrap();
        assert!(help.contains("default 20000,8000,3000"));
        assert!(!help.contains("For example") && !help.contains("--texture 4096") && !help.contains("--lods 39000"));
        for (query, name, opt) in [("uv atlas padding gutter packing", "build", "--texture-padding PX"),
            ("push the limb out of the body", "motion clear", "--between A,B")] {
            let found = find(query, 5, None, None).unwrap();
            let row = found["found"].as_array().unwrap().iter().find(|v| v["action"] == name).unwrap_or_else(|| panic!("{query}: {found}"));
            assert_eq!(row["lookup"], "command help");
            assert_eq!(row["run"], format!("globberator help {name}"));
            assert_eq!(row["call"], json!({"tool":"help","arguments":{"command":name}}));
            assert!(row["syntax"].as_str().unwrap().contains(opt), "{row}");
            let argv = to_argv("help", &row["call"]["arguments"]).unwrap();
            assert_eq!(format!("globberator {}", argv.join(" ")), row["run"].as_str().unwrap());
            let text = find_text(&found);
            assert!(text.contains(&format!("Help: globberator help {name}")) && text.contains("Syntax:"), "{text}");
        }
    }

    #[test]
    fn every_example_runs_and_every_lookup_resolves() {
        for a in ACTIONS {
            for e in a.either { assert!(a.args().any(|x| x.name == *e), "{} {e}", a.name); }
            assert!(!a.ways.is_empty() && !a.reads.is_empty() && !a.gives.is_empty() && !a.time.is_empty(), "{}", a.name);
            for w in a.ways {
                accept(&argv(w.run)).unwrap_or_else(|e| panic!("{}: {e}", w.run));
                assert!(w.run.starts_with(a.name), "{} is not {}", w.run, a.name);
                // The same thing as an MCP call comes back as the same command.
                let Some(call) = as_call(w.run) else { assert!(cli_only(a, w.run).is_some(), "{}", w.run); continue };
                assert_eq!(w.run.contains(" --out ") && !w.run.contains("--deliver"), a.way_writes(w) == Writes::Files && w.run.contains(" --out "), "{}", w.run);
                complete(a.command(), &call["arguments"]).unwrap();
                let (x, y) = (Args::parse(&to_argv(a.command(), &call["arguments"]).unwrap()), Args::parse(&argv(w.run)));
                assert_eq!((x.pos.join(" "), &x.kv, BTreeSet::from_iter(&x.flags)), (y.pos.join(" "), &y.kv, BTreeSet::from_iter(&y.flags)), "{}", w.run);
            }
        }
        // Every discovery row names an actionable technical lookup.
        for (target, _, _) in FIELDS {
            if target.starts_with("help") {
                let words = target.split_whitespace().skip(1).collect::<Vec<_>>();
                assert!(help(&words).is_ok(), "{target}");
            } else {
                assert!(crate::fields::canonical(target).unwrap().is_some(), "{target}");
            }
        }
    }

    #[test]
    fn help_names_every_argument_and_opens_nothing() {
        let all = usage();
        for a in ACTIONS {
            let one = help(&a.name.split(' ').collect::<Vec<_>>()).unwrap();
            for x in a.args() { assert!(one.contains(&x.shown()) && one.replace("\n", " ").contains(x.does.split(' ').next().unwrap()), "{} {}", a.name, x.name); }
            assert!(all.contains(&format!("  {}", a.name)) && one.len() < all.len() / 2, "{}", a.name);
        }
        assert!(help(&["motion"]).unwrap().contains("motion mend") && diag(help(&["motion", "none"]).unwrap_err()).allowed["enum"].as_array().unwrap().contains(&json!("mend")));
        assert_eq!(diag(help(&["moton"]).unwrap_err()).received,Some(json!("moton")));
        assert_eq!(diag(help(&["check"]).unwrap_err()).code,"command.retired");
        assert_eq!(diag(help(&["inspect"]).unwrap_err()).code,"command.retired");
        for fact in ["--glb FILE", "Structural", "required clips"] { assert!(help(&["validate"]).unwrap().contains(fact), "{fact}"); }
        for action in ["try","render"] { assert!(help(&[action]).unwrap().contains("--show stretch|overlap|floor|pieces")); }
    }

    #[test]
    fn help_sections_are_exact_and_never_hide_command_arguments() {
        let (a, _) = action(&["motion", "fit"]).unwrap();
        let sections = || vec![("", "Observation fields".to_owned()), ("points", "Point fields".to_owned())];
        let root = help_action(a, &[], sections()).unwrap();
        assert!(root.contains("--observations") && root.contains("Observation fields"));
        assert!(root.contains("globberator help motion fit points") && !root.contains("globberator guide"));
        assert!(!root.contains("Point fields"));
        assert_eq!(help_action(a, &["points"], sections()).unwrap(), "Point fields");
        for wrong in [&["point"][..], &["points", "extra"][..]] {
            let d=diag(help_action(a, wrong, sections()).unwrap_err());
            assert_eq!(d.code,"help.unknownSection");
            assert!(d.allowed["enum"].as_array().unwrap().contains(&json!("points")));
        }
        assert!(help(&["motion", "mend", "not-a-section"]).is_err());
    }

    // Report names must still exist as exact string literals in a producer for
    // this command, excluding all newly added result-help tables themselves.
    fn result_sources(command: &str) -> &'static [&'static str] {
        match command {
            "build" => &[
                include_str!("../../../gb-game/src/contacts.rs"),
                include_str!("../../../gb-game/src/material.rs"),
                include_str!("../../../gb-game/src/meta.rs"),
                include_str!("../../../gb-motion/src/anim/glide.rs"),
                include_str!("../../../gb-motion/src/anim/grip.rs"),
                include_str!("../../../gb-motion/src/anim/hold.rs"),
                include_str!("../../../gb-motion/src/anim/layer.rs"),
                include_str!("../../../gb-motion/src/anim/ops.rs"),
                include_str!("../../../gb-motion/src/anim/record.rs"),
                include_str!("../../../gb-motion/src/anim/settle.rs"),
                include_str!("../../../gb-motion/src/bake.rs"),
                include_str!("../../../gb-motion/src/dynamics.rs"),
                include_str!("../../../gb-motion/src/glides.rs"),
                include_str!("../../../gb-motion/src/graded.rs"),
                include_str!("../../../gb-motion/src/links.rs"),
                include_str!("../../../gb-motion/src/loose.rs"),
                include_str!("../../../gb-motion/src/pads.rs"),
                include_str!("../../../gb-motion/src/reuse.rs"),
                include_str!("../../../gb-motion/src/soft.rs"),
                include_str!("../../../gb-rig/src/asset.rs"),
                include_str!("../../../gb-rig/src/glide.rs"),
                include_str!("../../../gb-rig/src/rings.rs"),
                include_str!("../cmd.rs"),
                include_str!("../connections.rs"),
                include_str!("../deformations.rs"),
                include_str!("../membranes.rs"),
                include_str!("../pipeline.rs"),
                include_str!("../reference.rs"),
            ],
            "keep" | "kept" => &[include_str!("../keep.rs"), include_str!("../deformations.rs")],
            "motion audit" => &[
                include_str!("../motion_audit.rs"),
                include_str!("../pipeline.rs"),
            ],
            "validate" => &[
                include_str!("../validate.rs"),
            ],
            "motion balance" => &[
                include_str!("../touches/balance.rs"),
            ],
            "motion clear" => &[
                include_str!("../touches/clear.rs"),
            ],
            "motion deform" => &[
                include_str!("../motion_audit.rs"),
                include_str!("../motion_diagnose.rs"),
            ],
            "motion fit" => &[
                include_str!("../landmark_fit.rs"),
                include_str!("../landmark_fit/direction.rs"),
            ],
            "motion fluid" => &[
                include_str!("../touches/fluid.rs"),
            ],
            "motion mend" => &[
                include_str!("../touches/mend.rs"),
            ],
            "motion plan" => &[
                include_str!("../../../gb-motion/src/capability.rs"),
            ],
            "motion swing" => &[
                include_str!("../touches/swing.rs"),
                include_str!("../touches/swing/hits.rs"),
            ],
            "motion touch" => &[
                include_str!("../cmd.rs"),
                include_str!("../touches.rs"),
            ],
            "mount review" => &[
                include_str!("../mount_review.rs"),
            ],
            "reference compare" => &[
                include_str!("../reference.rs"),
            ],
            "reference measure" => &[
                include_str!("../silhouette.rs"),
            ],
            "reference propose" => &[
                include_str!("../reference.rs"),
            ],
            "rig fit" => &[
                include_str!("../rig_fit.rs"),
            ],
            "rig inspect" => &[
                include_str!("../rig_inspect.rs"),
                include_str!("../spine_report.rs"),
            ],
            "rig mass" => &[
                include_str!("../../../gb-rig/src/mass.rs"),
            ],
            "rig pose" => &[
                include_str!("../rig_pose.rs"),
            ],
            "rig reach" => &[
                include_str!("../reach.rs"),
            ],
            "rig resolve" => &[
                include_str!("../resolve.rs"),
            ],
            "sculpt preview" => &[
                include_str!("../reference.rs"),
            ],
            "study" => &[
                include_str!("../study.rs"),
            ],
            "try" => &[
                include_str!("../try_edit.rs"),
            ],
            _ => &[],
        }
    }

    fn without_result_facts(source: &str) -> String {
        let mut parts = source.split("// BEGIN RESULT FACTS");
        let mut out = parts.next().unwrap_or("").to_owned();
        for part in parts {
            let (_, original) = part.split_once("// END RESULT FACTS").expect("unclosed result facts");
            out.push_str(original);
        }
        out
    }

    #[test]
    fn result_sections_are_reachable_and_names_come_from_actual_writers() {
        let mut sections = 0;
        for a in ACTIONS {
            let facts = result_facts(a.name);
            let root_words: Vec<_> = a.name.split_whitespace().collect();
            let mut words = root_words.clone();
            words.push("results");
            if facts.is_empty() {
                assert!(help(&words).is_err(), "{}", a.name);
                continue;
            }
            sections += 1;
            let sources: Vec<_> = result_sources(a.name).iter().map(|s| without_result_facts(s)).collect();
            assert!(!sources.is_empty(), "missing writer sources: {}", a.name);
            let root = help(&root_words).unwrap();
            let pointer = format!("  globberator help {} results  (report fields and units)", a.name);
            assert_eq!(root.lines().filter(|line| *line == pointer.as_str()).count(), 1, "{}", a.name);
            let output = help(&words).unwrap();
            assert_eq!(output, result_help(a.name).unwrap());
            let mut seen = BTreeSet::new();
            for (name, meaning) in facts {
                assert!(seen.insert(name) && !meaning.is_empty() && !meaning.contains('\n'), "{} {name}", a.name);
                assert!(output.lines().any(|line| line.starts_with(&format!("{name}: "))), "{} {name}", a.name);
                let literal = format!("\"{name}\"");
                assert!(sources.iter().any(|source| source.contains(&literal)), "{}: {name} no longer occurs in its report writer", a.name);
            }
        }
        assert!(sections > 0);
    }

    #[test]
    fn parser_file_sections_are_short_unique_and_reachable() {
        for a in ACTIONS {
            let sections = file_help(a.name);
            if sections.is_empty() { continue; }
            assert_eq!(sections.iter().filter(|s| s.0.is_empty()).count(), 1, "{}", a.name);
            let mut names = BTreeSet::new();
            let words: Vec<_> = a.name.split_whitespace().collect();
            let root = help(&words).unwrap();
            for (name, text) in sections {
                assert!(names.insert(name) && !name.chars().any(char::is_whitespace), "{} {name}", a.name);
                assert!(!text.trim().is_empty() && text.chars().count() <= 4000, "{} {name}: {} characters", a.name, text.chars().count());
                if name.is_empty() {
                    assert!(root.contains(text.trim_end()), "{}: missing root fields", a.name);
                } else {
                    assert!(root.contains(&format!("globberator help {} {name}", a.name)));
                    let mut full = words.clone();
                    full.push(name);
                    assert_eq!(help(&full).unwrap(), text, "{} {name}", a.name);
                }
            }
        }
    }

    #[test]
    fn what_is_missing_or_not_there_is_named() {
        let no=|run:&str|diag(accept(&argv(run)).unwrap_err());
        let mend=no("motion mend r.json --clip walk");
        assert_eq!(mend.code,"argument.missing");
        assert!(mend.allowed["anyOf"].as_array().unwrap().contains(&json!({"required":["--bone"]})));
        assert!(mend.allowed["anyOf"].as_array().unwrap().contains(&json!({"required":["--between"]})));
        let clear=no("motion clear r.json");
        assert!(clear.allowed["required"].as_array().unwrap().contains(&json!("--clip")));
        assert_eq!(no("render --out d").code,"argument.missing");
        assert_eq!(no("motion men r.json").received,Some(json!("men")));
        assert_eq!(no("motion").code,"command.missingAction");
        let call=|tool:&str,args:Value|diag(complete(tool,&args).and_then(|_|to_argv(tool,&args)).unwrap_err());
        let missing=call("motion",json!({"action":"mend","recipe":"r"}));
        assert!(missing.allowed["required"].as_array().unwrap().contains(&json!("clip")));
        assert_eq!(call("motion",json!({"action":"audit","glb":"a.glb","gap":1})).path,"/gap");
        assert_eq!(call("kept",json!({"recipe":"r","id":"1","override":true})).code,"argument.retired");
        assert_eq!(call("try",json!({"recipe":"r","watch":true})).code,"argument.cliOnly");
        assert_eq!(call("motion",json!({"action":"samples","glb":"a","out":"b"})).code,"command.cliOnly");
        assert_eq!(to_argv("surface", &json!({"recipe":"r","x":2.0,"y":-0.5,"z":0})).unwrap(),["surface","r","2","-0.5","0"]);
        assert_eq!(call("nothing",json!({})).code,"command.unknown");
    }

    /// Exercised against every row of the command table, including optional
    /// values which used to be silently treated as absent.
    #[test]
    fn every_option_has_its_declared_arity() {
        for action in ACTIONS {
            for x in action.args().filter(|x| !x.placed()) {
                let mut cli: Vec<String> = action.name.split(' ').map(String::from).collect();
                cli.push(format!("--{}", x.name));
                let received=if x.form==Form::Flag{cli.push("true".into());Some(json!("true"))}else{None};
                let d=diag(accept(&cli).unwrap_err());
                assert_eq!(d.code,"argument.invalidValue","{cli:?}");
                assert_eq!(d.path,format!("--{}",x.name)," {cli:?}");
                assert_eq!(d.received,received,"{cli:?}");
            }
        }
        for (run, setting) in [
            ("build r --out d --dense false", "--dense"),
            ("build r --out d --dense --dense true", "--dense"),
            ("build r --out d --voxel .01 --voxel", "--voxel"),
            ("build r --out d --voxel --voxel .01", "--voxel"),
            ("build r --out d --ao-rays", "--ao-rays"),
            ("keep r --ao-rays", "--ao-rays"),
            ("keep --check", "--check"),
            ("build r --check kept --out d", "--check"),
            ("render --glb file --out d --check", "--check"),
            ("find --ao-rays 1", "--ao-rays"),
            ("new --out --name name", "--out"),
        ] {
            let d=diag(accept(&argv(run)).unwrap_err());
            assert_eq!(d.path,setting,"{run}");
        }
        for run in ["build true --out d --dense --ao-rays 1", "keep r --ao-rays 1",
            "build false --out d --voxel 1e-2", "surface r -1.5 0 1e-4",
            "attach r shape --out n --theta -90", "video --glb file --out v.mp4 --seconds 0",
            "motion touch r --lod all --between a,b --between c,d"] {
            accept(&argv(run)).unwrap_or_else(|e| panic!("{run}: {e}"));
        }
    }

    #[test]
    fn detail_level_is_exact_and_shared() {
        for (s, want) in [("0", 0), ("-0.0", 0), (".00", 0), ("1", 1), ("+2", 2), ("01", 1),
            ("1.0", 1), ("2.00e+0", 2), ("100e-2", 1), (".3e1", 3), ("0e999999999999999999999", 0)] {
            assert_eq!(index_value(s), Some(want), "{s}");
        }
        assert_eq!(index_value(&usize::MAX.to_string()), Some(usize::MAX));
        for s in ["-1", "-0.1", "0.9", "1.7", "NaN", "nan", "inf", "1e99999999999999", "1e-99999999999999",
            "1.00000000000000001", "0.0000000000000000001", ".", "1e", "1e+-0", "all", "", "1.2.0"] {
            assert_eq!(index_value(s), None, "{s}");
        }
        assert_eq!(index_value(&format!("{}0", usize::MAX)), None);
        let lod_actions = ACTIONS.iter().filter(|a| a.args().any(|x| x.name == "lod"));
        let mut count = 0;
        for action in lod_actions {
            count += 1;
            let mut cli = argv(action.name);
            cli.push("--lod".into());
            for bad in ["-1", "0.9", "1.7", "nan", "inf", "1e-999", "not-a-level"] {
                let mut words = cli.clone();
                words.push(bad.into());
                let d=diag(accept(&words).unwrap_err());
                assert_eq!((d.code,d.path.as_str()),("argument.invalidValue","--lod"),"{words:?}");
            }
            for bad in [json!(-1), json!(0.9), json!(1.7), json!("nan"), json!("not-a-level"), json!(true), json!([])] {
                let mut args = json!({"lod": bad});
                if let Some(act) = action.act() { args["action"] = json!(act); }
                let d=diag(to_argv(action.command(),&args).unwrap_err());
                assert_eq!((d.code,d.path.as_str()),("argument.invalidValue","/lod"),"{args}");
                assert_eq!(d.received.as_ref(),args.get("lod"));
            }
            for good in [json!(0), json!(1.0), json!("2e0")] {
                let mut args = json!({"lod": good});
                if let Some(act) = action.act() { args["action"] = json!(act); }
                assert!(to_argv(action.command(), &args).is_ok(), "{args}");
            }
        }
        assert_eq!(count, 7); // render/video, motion deform/touch, reference render/lock/compare
        assert!(to_argv("motion", &json!({"action": "touch", "lod": "all"})).is_ok());
        assert!(to_argv("motion", &json!({"action": "deform", "lod": "all"})).is_err());
        let schemas = tools();
        let render = schemas.iter().find(|s| s["name"] == "render").unwrap();
        assert_eq!(render["inputSchema"]["properties"]["lod"]["type"], "integer");
        assert_eq!(render["inputSchema"]["properties"]["lod"]["minimum"], 0);
        let motion = schemas.iter().find(|s| s["name"] == "motion").unwrap();
        assert_eq!(motion["inputSchema"]["properties"]["lod"]["anyOf"][0]["type"], "integer");
    }

    #[test]
    fn valid_json_booleans_and_finite_numbers_are_not_extra_flags() {
        for v in [json!(true), json!(false), Value::Null] {
            let a = to_argv("build", &json!({"recipe": "true", "out": "d", "dense": v, "voxel": "1e-2"})).unwrap();
            accept(&a).unwrap();
            assert_eq!(a.iter().any(|s| s == "--dense"), v == true);
        }
        for v in [json!("true"), json!("false"), json!(1), json!([]), json!({})] {
            let d=diag(to_argv("build",&json!({"recipe":"r","out":"d","dense":v})).unwrap_err());
            assert_eq!((d.code,d.path.as_str()),("argument.invalidValue","/dense"));
            assert_eq!(d.received,Some(v));assert_eq!(d.allowed,json!({"type":"boolean"}));
        }
        for bad in ["NaN", "nan", "inf", "1e999", "not-a-number"] {
            let d=diag(accept(&argv(&format!("build r --out d --voxel {bad}"))).unwrap_err());
            assert_eq!((d.code,d.path.as_str()),("argument.invalidValue","--voxel"));
            assert_eq!(d.received,Some(json!(bad)));assert_eq!(d.allowed,json!({"type":"number"}));
            assert!(to_argv("build", &json!({"recipe": "r", "out": "d", "voxel": bad})).is_err());
        }
        assert_eq!(diag(accept(&argv("surface r NaN 0 0")).unwrap_err()).received,Some(json!("NaN")));
        assert!(to_argv("surface", &json!({"recipe": "r", "x": -1.5, "y": 0, "z": "1e-4"})).is_ok());
    }

    fn found(q: &str) -> Vec<String> { find(q, 5, None, None).unwrap()["found"].as_array().unwrap().iter().map(|r| r["action"].as_str().or(r["recipeField"].as_str()).or(r["run"].as_str()).unwrap().to_string()).collect() }

    #[test]
    fn a_problem_leads_to_its_tool() {
        for (q, tool) in [("shoulder goes flat", "rig pose"), ("feet drift in stance", "motion audit"), ("flipper intersects body", "motion touch"), ("silhouette differs from the photo", "reference compare"), ("mesh tears", "motion deform"),
            ("need to inspect a joint", "rig inspect"), ("recover a kept version", "kept"), ("the horn is buried in the head", "mount review"), ("loop pops at the seam", "video"), ("preview is too slow", "try"), ("too many triangles", "build"),
            ("make the belly jiggle", "loose"), ("fit landmarks from a photo", "rig fit"), ("see which clips it can play", "motion list"), ("list generators", "describe"), ("sculpt fur in blender", "globberator help build"), ("record an mp4", "video")] {
            let f = found(q);
            assert!(f.iter().take(3).any(|x| x == tool), "{q}: {f:?}");
        }
        for q in ["scene","branch","floor","uneven ground","climbing","stairs","slope"] {
            assert!(found(q).iter().take(3).any(|x|x=="motion.clips.scene"),"{q}: {:?}",found(q));
        }
        let blender = find("sculpt fur in blender", 5, None, None).unwrap();
        let handoff = blender["found"].as_array().unwrap().iter().find(|r| r["alsoRun"].is_string()).unwrap();
        assert_eq!(handoff["alsoRun"], "python3 blender_tools.py handoff RECIPE --out DIR");
        assert_eq!(handoff["call"]["tool"], "help");
        assert!(handoff["cliOnly"].as_str().unwrap().contains("Python/Blender"));
        assert!(handoff["needs"].as_str().unwrap().contains("compiled globberator"));
        for q in ["upright body", "biped mount", "standing mount directions"] {
            assert!(found(q).iter().take(3).any(|x|x=="spine"), "{q}: {:?}", found(q));
        }
        // The query discovers both trunk and swept-volume fields.
        let f = found("caps taper");
        assert!(f.iter().take(3).any(|p| p == "spine") && f.iter().take(3).any(|p| p == "parts.params.prims.shapes"), "{f:?}");
        // A named command comes first, and action rankings have no prerequisite insertion.
        for a in ACTIONS { assert_eq!(found(a.name)[0], a.name); }
        let f = found("collapsed shoulder");
        let at = |n: &str| f.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} in {f:?}"));
        assert!(at("rig pose") < at("motion mend") && at("motion deform") < at("motion mend"));
        let f = found("push the limb out of the body");
        assert_eq!(f.first().map(String::as_str), Some("motion clear"), "{f:?}");
        assert!(f.iter().any(|x| x == "motion touch"), "{f:?}");
        for (q, repair) in [("collapsed shoulder", "motion mend"), ("push the limb out of the body", "motion clear")] {
            let v = find(q, 5, None, None).unwrap();
            assert!(v["found"].as_array().unwrap().iter().all(|r| r.get("measureFirst").is_none()), "{v}");
            assert!(!help(&repair.split_whitespace().collect::<Vec<_>>()).unwrap().contains("Measure first"));
        }
        // Nothing fits, or too little is said.
        let v = find("zebra quantum", 5, None, None).unwrap();
        assert!(v["found"].as_array().unwrap().is_empty() && v["next"].as_str().unwrap().contains("Nothing fits"));
        assert!(found("the").is_empty() || find("the", 5, None, None).is_ok());
        assert!(find("feet", 5, Some("nothing"), None).is_err() && find("feet", 0, None, None).is_err());
        for r in find("clip", 20, Some("measure"), Some("glb")).unwrap()["found"].as_array().unwrap() { assert!(r["kind"] == "measure" && r["takes"].as_str().unwrap().contains("GLB"), "{r}"); }
        let some = find("", 5, None, Some("glb")).unwrap().to_string();
        assert!(some.contains("motion audit") && !some.contains("rig edit"), "{some}");
        let index = find("", 5, None, None).unwrap();
        for a in ACTIONS { assert!(index["index"].as_array().unwrap().iter().any(|g| g["actions"].as_array().unwrap().iter().any(|x| x == a.name))); }
        assert!(find_text(&index).len() < 2000);
    }

    #[test]
    fn find_shape_and_contact_from_everyday_words() {
        for (q,want) in [
            ("robe draped over the shoulders","parts.params.prims.shapes"),
            ("thigh pokes through the stomach when sitting","motion touch"),
            ("shoulder looks hollow with the arm down","motion mend"),
            ("fatter tail base without moving the joints","limbs"),
            ("rings where shapes blend","parts.params.prims.shapes.blend"),
            ("shape blend order","parts.params.prims.shapes.blend")
        ] {
            let f=found(q);
            assert!(f.iter().take(3).any(|n|n==want),"{q}: {f:?}");
        }
        let cheeks=found("hollow cheeks");
        assert_eq!(cheeks.first().map(String::as_str),Some("sculpt"),"{cheeks:?}");
        let body=found("hollow body");
        assert_eq!(body.first().map(String::as_str),Some("parts.params.prims.shapes"),"{body:?}");
        let f=find("shoulder looks hollow with the arm down",5,None,None).unwrap();
        assert!(f["found"].as_array().unwrap().iter().any(|r| r["action"]=="motion mend" && r["syntax"].as_str().unwrap().contains("--form")));
    }

    #[test]
    fn find_muscle_motion_and_soft_skin() {
        for q in ["muscle", "muscle that flexes", "biceps", "bicep", "tendon", "triceps tensing", "muscle effort"] {
            let f = found(q);
            assert_eq!(f.first().map(String::as_str), Some("shapes"), "{q}: {f:?}");
        }
        assert_eq!(found("flab").first().map(String::as_str), Some("loose"));
        // Building the resting mass is different from changing the animated skin.
        let f = found("static muscle belly");
        assert_eq!(f.first().map(String::as_str), Some("parts.params.prims.shapes"), "{f:?}");
    }

    #[test]
    fn find_picture_requests_by_medium_and_subject() {
        for q in ["picture","see","look at","view","see my model"] {
            let f=found(q);
            assert!(f.first().is_some_and(|n|matches!(n.as_str(),"try"|"render")),"{q}: {f:?}");
        }
        let f=find("picture of the walk",5,None,None).unwrap();
        assert!(f["found"].as_array().unwrap().iter().take(3).any(|r|
            r["action"].as_str().is_some_and(|n|matches!(n,"try"|"render")) &&
            r["syntax"].as_str().is_some_and(|s|s.contains("--clip"))),"{f}");
        for q in ["joint limits look","joint limits","joint range"] {
            let f=found(q);
            assert!(f.iter().take(2).any(|n|n=="rom"),"{q}: {f:?}");
        }
        // A specific technical query keeps its specific lookup, rather
        // than being redirected into a generic picture tool.
        assert!(found("need to inspect a joint").iter().take(3).any(|n|n=="rig inspect"));
        assert!(found("shape blend order").iter().take(3).any(|n|n=="parts.params.prims.shapes.blend"));
    }

    #[test]
    fn find_bone_length_measurement() {
        for q in ["bone length","bone changes length"] {
            let f=found(q);
            assert!(f.iter().take(3).any(|n|n=="motion audit"), "{q}: {f:?}");
        }
    }

    #[test]
    fn find_shape_keys_and_hand_pose_capability() {
        for q in ["shape keys","shape key","hand pose","open palm","close fist","curl fingers","thumb","mitten","blend shape","morph"] {
            let f=found(q);
            assert!(f.iter().take(3).any(|n|n=="shapes"), "{q}: {f:?}");
        }
    }

    /// A value can't become an option, and one of another type is refused before anything runs.
    #[test]
    fn a_value_stays_a_value() {
        let no=|tool:&str,args:Value|diag(complete(tool,&args).and_then(|_|to_argv(tool,&args)).unwrap_err());
        for (tool,args,path,value) in [
            ("kept",json!({"recipe":["r.json","--override"],"id":"0002","note":"reason"}),"/recipe",json!(["r.json","--override"])),
            ("kept",json!({"recipe":"r.json","id":"0002","note":"--override"}),"/note",json!("--override")),
            ("kept",json!({"recipe":"--override","id":"0002"}),"/recipe",json!("--override")),
            ("kept",json!({"recipe":"r.json","restore":"yes"}),"/restore",json!("yes")),
            ("motion",json!({"action":"clear","recipe":"r","clip":"walk","between":["A,B","--force"]}),"/between",json!(["A,B","--force"]))
        ] {
            let d=no(tool,args);
            assert_eq!((d.code,d.path.as_str()),("argument.invalidValue",path));
            assert_eq!(d.received,Some(value));
        }
        // Every argument of every action, given an option for a value.
        for a in ACTIONS.iter().filter(|a| a.user_only.is_empty()) {
            for x in a.args().filter(|x| x.cli_only.is_empty()) {
                for bad in [json!("--override"), json!(["a", "--override"]), json!({"--override": true}), json!(true)] {
                    let mut args = json!({under(x.name.split('|').next().unwrap()): bad});
                    if let Some(act) = a.act() { args["action"] = json!(act); }
                    match to_argv(a.command(), &args) {
                        Err(_) => {}
                        // An object is one value of JSON, and true turns an option on.
                        Ok(argv) => assert!(!argv.iter().any(|s| s == "--override") && (x.form == Form::Flag || x.holds == Value_::Object), "{} {}: {argv:?}", a.name, x.name),
                    }
                }
            }
        }
        // What is allowed still goes through whole: a negative number, a list, words with spaces.
        assert_eq!(to_argv("surface", &json!({"recipe": "r", "x": 0, "y": -1.25, "z": 3})).unwrap(), ["surface", "r", "0", "-1.25", "3"]);
        assert_eq!(to_argv("kept", &json!({"recipe": "r", "id": "0002", "reject": true, "note": "too thin - see --form"})).unwrap()[4..], ["--reject", "--note", "too thin - see --form"]);
    }

    /// Asked of the program and not of the table: what is said to change nothing leaves the folder as it was.
    #[test]
    fn what_changes_nothing_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("gb-writes-{}", std::process::id()));
        gb_core::file_access::create_dir_all(&dir).unwrap();
        let recipe = dir.join("r.json");
        gb_core::file_access::write(&recipe, include_str!("../../tests/fixtures/bodies/walker.json")).unwrap();
        let holds = || gb_core::file_access::read_dir(&dir).unwrap().map(|f| { let p = f.unwrap().path(); (p.clone(), gb_core::file_access::read(p).unwrap_or_default()) }).collect::<std::collections::BTreeMap<_, _>>();
        let before = holds();
        let mut ran = 0;
        for a in ACTIONS.iter().filter(|a| a.user_only.is_empty()) {
            for w in a.ways.iter().filter(|w| a.way_writes(w) == Writes::Nothing && w.run.split(' ').any(|s| s == "RECIPE") && !w.run.contains(".json") && !w.run.contains("GLB")) {
                let argv: Vec<String> = words(w.run).into_iter().map(|s| if s == "RECIPE" { recipe.display().to_string() } else { s }).collect();
                if crate::cmd::dispatch(&argv).is_ok() { ran += 1; }
                assert!(holds() == before, "{} wrote something", w.run);
            }
        }
        assert!(ran >= 7, "only {ran} ran");
        gb_core::file_access::remove_dir_all(dir).unwrap();
        // The three that do more than their command are said to, in both answers.
        for (q, run, writes) in [("restore an earlier version", "--restore", "recipe"), ("hand over the finished files", "--deliver", "files")] {
            let v = find(q, 5, None, None).unwrap();
            let r = v["found"].as_array().unwrap().iter().find(|r| r["syntax"].as_str().is_some_and(|s| s.contains(run))).unwrap_or_else(|| panic!("{q}: {v}"));
            assert!(r["writes"] == writes, "{r}");
            assert!(find_text(&v).contains(if writes == "recipe" { "replaces the recipe" } else { "Needs ffmpeg" }), "{}", find_text(&v));
        }
        let v = find("live automatic reload watch file", 5, None, None).unwrap();
        assert!(v["found"][0]["cliOnly"].as_str().unwrap().contains("never returns") && v["found"][0]["call"] == json!({"tool":"help","arguments":{"command":"try"}}) && find_text(&v).contains("Only in the command line"), "{v}");
    }

    /// Questions written before the search was scored on them, and not used to choose its words.
    /// Don't add words for the ones it misses: write new questions for that. When a change makes this worse, look at why.
    #[test]
    fn questions_it_was_not_made_for() {
        let (mut three, mut five, mut missed) = (0, 0, vec![]);
        for line in include_str!("../../tests/fixtures/find-unseen.txt").lines() {
            let (q, want) = line.split_once('|').unwrap();
            let f = found(q);
            match f.iter().position(|x| want.split(',').any(|w| w == x)) { Some(at) => { five += 1; if at < 3 { three += 1; } } None => missed.push(q) }
        }
        assert!(three >= 19 && five >= 21, "top 3 {three}, top 5 {five}, missed {missed:?}");
    }

    #[test]
    fn the_tools_say_what_each_action_takes() {
        let tools = tools();
        let tool = |n: &str| tools.iter().find(|t| t["name"] == n).unwrap();
        for a in ACTIONS.iter().filter(|a| a.user_only.is_empty()) {
            let schema = &tool(a.command())["inputSchema"];
            if let Some(act) = a.act() { assert!(schema["properties"]["action"]["enum"].as_array().unwrap().iter().any(|x| x == act)); }
            for x in a.args() { for n in x.name.split('|') { assert_eq!(schema["properties"].get(under(n)).is_some(), x.cli_only.is_empty(), "{} {n}", a.name); } }
        }
        let motion = &tool("motion")["inputSchema"]["properties"];
        assert!(motion["lod"]["anyOf"][0]["type"] == "integer" && motion["ends"]["enum"] == json!(["keep", "free"]) && motion["action"]["description"].as_str().unwrap().contains("mend needs recipe, clip, bone or between"));
        assert!(tools.iter().all(|t| t["name"] != "mcp"));
    }
}
