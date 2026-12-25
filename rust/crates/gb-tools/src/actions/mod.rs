//! What the program can do: the help, `find`, the options a command takes and the MCP tools, all from one table.
mod find;
mod table;
pub use find::{find, find_text};
pub use table::{ACTIONS, FIELDS};

use crate::cmd::Args;
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};

/// What an action is for. Looking and measuring change nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Start, Look, Measure, Edit, Repair, Check, Share }
impl Kind {
    pub const ALL: [(Kind, &'static str, &'static str); 7] = [
        (Kind::Start, "start", "Start and find out"), (Kind::Look, "look", "Look, and change nothing"), (Kind::Measure, "measure", "Measure what is wrong"), (Kind::Edit, "edit", "Edit"),
        (Kind::Repair, "repair", "Repair or search, after measuring"), (Kind::Check, "check", "Check and keep versions"), (Kind::Share, "share", "Export and share")];
    pub fn name(self) -> &'static str { Self::ALL.iter().find(|k| k.0 == self).unwrap().1 }
}

#[derive(Clone, Copy, PartialEq)]
enum Form { Place, Option, Flag }
#[derive(Clone, Copy, PartialEq)]
enum Value_ { Text, Number, List, Object }

/// One argument. One that goes by its place can be either of two, as in `glb|recipe`.
#[derive(Clone, Copy)]
pub struct Arg { pub name: &'static str, pub val: &'static str, pub does: &'static str, pub needed: bool, form: Form, holds: Value_, rest: bool, /// Why it is only in the command line.
    pub cli_only: &'static str }
const fn arg(name: &'static str, val: &'static str, does: &'static str, form: Form, holds: Value_) -> Arg { Arg { name, val, does, needed: false, form, holds, rest: false, cli_only: "" } }
const fn pos(name: &'static str, val: &'static str, does: &'static str) -> Arg { arg(name, val, does, Form::Place, Value_::Text) }
const fn opt(name: &'static str, val: &'static str, does: &'static str) -> Arg { arg(name, val, does, Form::Option, Value_::Text) }
const fn num(name: &'static str, val: &'static str, does: &'static str) -> Arg { arg(name, val, does, Form::Option, Value_::Number) }
const fn flag(name: &'static str, does: &'static str) -> Arg { arg(name, "", does, Form::Flag, Value_::Text) }
impl Arg {
    const fn need(self) -> Arg { Arg { needed: true, ..self } }
    /// Goes by its place.
    const fn at(self) -> Arg { Arg { form: Form::Place, ..self } }
    /// Can be given more than once.
    const fn many(self) -> Arg { Arg { holds: Value_::List, ..self } }
    const fn object(self) -> Arg { Arg { holds: Value_::Object, ..self } }
    /// Takes every place that is left.
    const fn rest(self) -> Arg { Arg { rest: true, ..self } }
    const fn cli(self, why: &'static str) -> Arg { Arg { cli_only: why, ..self } }
    pub fn placed(&self) -> bool { self.form == Form::Place }
    /// `RECIPE` or `--clip NAME`.
    fn shown(&self) -> String {
        let more = if self.holds == Value_::List || self.rest { " ..." } else { "" };
        match self.form { Form::Place => format!("{}{more}", self.val), Form::Option => format!("--{} {}{more}", self.name, self.val), Form::Flag => format!("--{}", self.name) }
    }
    /// The words it can be, when those are all there is.
    fn choices(&self) -> Option<Vec<&'static str>> {
        (self.val.contains('|') && self.val.bytes().all(|c| c.is_ascii_lowercase() || c == b'|' || c == b'-')).then(|| self.val.split('|').collect())
    }
}

/// One thing to use an action for: what to run, what that does, and the words for the problem it solves.
pub struct Way { pub run: &'static str, pub does: &'static str, pub words: &'static str }

pub struct Action {
    pub name: &'static str,
    pub does: &'static str,
    pub kind: Kind,
    /// What it takes, and what comes back.
    pub reads: &'static str,
    pub gives: &'static str,
    /// Whether it writes a changed recipe. It never changes the one it was given.
    pub edits: bool,
    pub time: &'static str,
    pub limits: &'static str,
    /// What has to be installed.
    pub needs: &'static str,
    pub guide: &'static str,
    args: &'static [&'static [Arg]],
    /// One of these is needed.
    either: &'static [&'static str],
    /// What to measure with before it.
    pub first: &'static [&'static str],
    /// Why it isn't an MCP tool.
    pub user_only: &'static str,
    pub ways: &'static [Way],
}

impl Action {
    pub fn command(&self) -> &'static str { self.name.split(' ').next().unwrap() }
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
    let mut out = String::from("usage: globberator <command> [args]\n\n  globberator find WORDS          the tool for a problem, such as find \"feet slide\"\n  globberator help COMMAND        what one command takes\n  globberator guide               a page on each task\n");
    for (kind, _, title) in Kind::ALL {
        out += &format!("\n{title}\n");
        for a in ACTIONS.iter().filter(|a| a.kind == kind) { out += &format!("  {}\n      {}\n", wrap(&a.synopsis(), 2, 8, 118), wrap(a.does, 6, 6, 118)); }
    }
    out + "\nviews: side front three_quarter top rear head paw paw_side low_side part:UID joint:BONE"
}

/// Help for the words after `help`: one action, a command with several, or everything.
pub fn help(words: &[&str]) -> Result<String> {
    if words.is_empty() { return Ok(usage()); }
    if let Some((a, _)) = action(words) { return Ok(help_one(a)); }
    let all = of(words[0]);
    if all.is_empty() || words.len() > 1 { bail!("{}", unknown(words)); }
    let mut out = format!("globberator {} ACTION\n\n", words[0]);
    for a in &all { out += &format!("  {:<20} {}\n", a.name, a.does); }
    Ok(out + &format!("\nglobberator help {} says what one takes\n", all[0].name))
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
    out += &format!("\nTakes {}. Gives {}. Time: {}.\n", a.reads, a.gives, a.time);
    if !a.limits.is_empty() { out += &format!("Limits: {}.\n", a.limits); }
    if !a.needs.is_empty() { out += &format!("Needs {} installed.\n", a.needs); }
    if !a.first.is_empty() { out += &format!("Measure first with {}.\n", a.first.join(" or ")); }
    if !a.user_only.is_empty() { out += &format!("Not an MCP tool: {}.\n", a.user_only); }
    out += "\nFor example\n";
    for w in a.ways { out += &format!("  globberator {}\n      {}\n", w.run, w.does); }
    out + &format!("\nMore: globberator guide {}\n", a.guide)
}

/// What to say about a command or an action that isn't there.
fn unknown(words: &[&str]) -> String {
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
const QUIET: [&str; 3] = ["ao-rays", "debug-clip", "check"];

/// Refuse an action that isn't there, an option it doesn't take, and one that lacks what it needs. Left alone, a
/// misspelled option would do nothing, and what comes back would look like the answer to it.
pub fn accept(argv: &[String]) -> Result<()> {
    if of(&argv[0]).is_empty() { bail!("{}", unknown(&argv.iter().map(String::as_str).collect::<Vec<_>>())); }
    known(argv)?;
    needs(argv)
}

pub(crate) fn known(argv: &[String]) -> Result<()> {
    let Some((cmd, rest)) = argv.split_first().filter(|a| !of(a.0).is_empty()) else { return Ok(()) };
    let a = Args::parse(rest);
    let mut words = vec![cmd.as_str()];
    words.extend(a.pos.first().map(String::as_str));
    let Some((action, _)) = action(&words) else { bail!("{}", unknown(&words)) };
    let mut takes: Vec<&str> = action.args().filter(|x| !x.placed()).map(|x| x.name).collect();
    takes.sort_unstable();
    if let Some(o) = a.kv.keys().chain(&a.flags).find(|o| !takes.contains(&o.as_str()) && !QUIET.contains(&o.as_str())) {
        if takes.is_empty() { bail!("{} has no option --{o}. It takes none", action.name); }
        bail!("{} has no option --{o}. It takes {}", action.name, takes.iter().map(|t| format!("--{t}")).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

fn needs(argv: &[String]) -> Result<()> {
    let a = Args::parse(&argv[1..]);
    // How a kept version checks itself.
    if a.get("check").is_some() { return Ok(()); }
    let mut words = vec![argv[0].as_str()];
    words.extend(a.pos.iter().map(String::as_str));
    let Some((action, taken)) = action(&words) else { return Ok(()) };
    let given = a.pos.len() + 1 - taken;
    let has = |name: &str| a.get(name).is_some() || a.flag(name);
    let mut missing: Vec<String> = action.args().filter(|x| x.placed() && x.needed).skip(given).map(|x| x.val.to_string()).collect();
    missing.extend(action.args().filter(|x| !x.placed() && x.needed && a.get(x.name).is_none()).map(|x| x.shown()));
    if !action.either.is_empty() && !action.args().any(|x| action.either.contains(&x.name) && if x.placed() { given > 0 } else { has(x.name) }) {
        missing.push(action.args().filter(|x| action.either.contains(&x.name)).map(|x| x.shown()).collect::<Vec<_>>().join(" or "));
    }
    if missing.is_empty() { return Ok(()); }
    bail!("{} needs {}. See globberator help {}", action.name, missing.join(", "), action.name)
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
                // A number for one action and a word for another, such as a level or all.
                (_, Value_::Number) if uses.iter().any(|u| u.1.holds != Value_::Number) => json!({"type": "string"}),
                (_, Value_::Number) => json!({"type": "number"}),
                (_, Value_::Object) => json!({"type": "object"}),
                (_, Value_::List) if uses.iter().all(|u| u.1.holds == Value_::List) => json!({"type": "array", "items": {"type": "string"}}),
                // One action takes several of what another takes one of.
                (_, Value_::List) => json!({"type": ["array", "string"], "items": {"type": "string"}}),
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
    if all.is_empty() { bail!("{}", unknown(&[tool])); }
    let act = args["action"].as_str().or(if all.len() == 1 { all[0].act() } else { None });
    if all[0].act().is_none() { return Ok(all[0]); }
    let words: Vec<&str> = [tool].into_iter().chain(act).collect();
    all.into_iter().find(|a| a.act() == act).ok_or_else(|| anyhow::anyhow!("{}", unknown(&words)))
}

/// Refuse an MCP call that lacks what its action needs, by the names the tool gives them.
pub fn complete(tool: &str, args: &Value) -> Result<()> {
    let a = called(tool, args)?;
    let there = |k: &str| k.split('|').any(|k| args.get(under(k)).is_some_and(|v| !v.is_null() && *v != json!(false)));
    let mut missing: Vec<String> = a.args().filter(|x| x.needed && !there(x.name)).map(|x| under(x.name).replace('|', " or ")).collect();
    if !a.either.is_empty() && !a.either.iter().any(|e| there(e)) { missing.push(a.either.iter().map(|e| under(e)).collect::<Vec<_>>().join(" or ")); }
    if missing.is_empty() { return Ok(()); }
    bail!("{} needs {}. The help tool with command {:?} says what it takes", a.name, missing.join(", "), a.name)
}

/// MCP arguments as a command line. What an action doesn't take, or only the user can ask for, is refused.
pub fn to_argv(tool: &str, args: &Value) -> Result<Vec<String>> {
    let a = called(tool, args)?;
    if !a.user_only.is_empty() { bail!("{} is not an MCP tool: {}", a.name, a.user_only); }
    let empty = Map::new();
    let given = args.as_object().unwrap_or(&empty);
    // A whole number is written as one, for a command that counts with it.
    let text = |v: &Value| match v { Value::String(s) => s.clone(), Value::Number(n) => n.as_f64().filter(|n| n.fract() == 0.0 && n.abs() < 1e15).map_or(n.to_string(), |n| format!("{n:.0}")), v => v.to_string() };
    let there = |k: &str| given.get(k).filter(|v| !v.is_null() && **v != json!(false));
    let mut argv: Vec<String> = a.name.split(' ').map(String::from).collect();
    let mut used = vec![];
    if a.act().is_some() { used.push("action".to_string()); }
    for x in a.args().filter(|x| x.placed()) {
        if let Some(n) = x.name.split('|').map(under).find(|n| there(n).is_some()) {
            match there(&n).unwrap() { Value::Array(l) => argv.extend(l.iter().map(text)), v => argv.push(text(v)) }
            used.push(n);
        }
    }
    for (k, v) in given {
        if used.contains(k) { continue; }
        let Some(x) = a.args().find(|x| !x.placed() && under(x.name) == *k) else {
            if there(k).is_none() { continue; }
            bail!("{} has no argument {k}. It takes {}", a.name, a.args().filter(|x| x.cli_only.is_empty()).map(|x| under(x.name).replace('|', ", ")).collect::<Vec<_>>().join(", "));
        };
        if !x.cli_only.is_empty() { bail!("{k} is only in the command line: {}", x.cli_only); }
        let mut one = |v: &Value| match v { Value::Bool(false) | Value::Null => {} Value::Bool(true) => argv.push(format!("--{}", x.name)), v => argv.extend([format!("--{}", x.name), text(v)]) };
        match v { Value::Array(l) => l.iter().for_each(&mut one), v => one(v) }
    }
    Ok(argv)
}

/// A command line as an MCP call, for the examples.
fn as_call(run: &str) -> Option<Value> {
    let argv = words(run);
    let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let (a, taken) = action(&refs)?;
    if !a.user_only.is_empty() { return None; }
    let given = Args::parse(&argv[taken..]);
    let mut args = Map::new();
    if let Some(act) = a.act() { args.insert("action".into(), json!(act)); }
    let number = |x: &Arg, s: &str| match (x.holds, s.parse::<f64>()) { (Value_::Number, Ok(n)) => s.parse::<i64>().map_or(json!(n), |n| json!(n)), (Value_::List, _) => json!([s]), _ => json!(s) };
    let places: Vec<&Arg> = a.args().filter(|x| x.placed()).collect();
    for (i, x) in places.iter().enumerate().take(given.pos.len()) {
        // The last takes what is left, as in `help motion mend`.
        let s = &if i + 1 == places.len() { given.pos[i..].join(" ") } else { given.pos[i].clone() };
        // `GLB|RECIPE` is whichever the example gives.
        let name = if x.name.contains('|') { s.to_lowercase() } else { under(x.name) };
        args.insert(name, number(x, s));
    }
    for (k, v) in &given.kv { let x = a.args().find(|x| x.name == k)?; args.insert(under(k), number(x, v.last()?)); }
    for k in &given.flags { if !a.args().find(|x| x.name == k)?.cli_only.is_empty() { return None; } args.insert(under(k), json!(true)); }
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
        let known: BTreeSet<&str> = ACTIONS.iter().flat_map(|a| a.args().map(|x| x.name)).chain(QUIET).collect();
        for code in [CODE, include_str!("../keep.rs")] {
            for by in ["a.get(\"", "a.flag(\"", "a.num(\"", "a.list(\"", "a.all(\""] {
                for s in code.split(by).skip(1) { let o = s.split('"').next().unwrap(); assert!(known.contains(o), "--{o} is read and in no row"); }
            }
        }
    }

    #[test]
    fn every_example_runs_and_every_link_leads_somewhere() {
        for a in ACTIONS {
            let page = crate::guide::guide(Some(a.guide)).unwrap_or_else(|e| panic!("{}: {e}", a.name));
            assert!(page.starts_with('#'), "{} leads to {}", a.name, a.guide);
            for f in a.first { assert!(ACTIONS.iter().any(|b| b.name == *f && b.kind == Kind::Measure || b.name == *f && b.kind == Kind::Check), "{} {f}", a.name); }
            for e in a.either { assert!(a.args().any(|x| x.name == *e), "{} {e}", a.name); }
            assert!(!a.ways.is_empty() && !a.reads.is_empty() && !a.gives.is_empty() && !a.time.is_empty(), "{}", a.name);
            for w in a.ways {
                accept(&argv(w.run)).unwrap_or_else(|e| panic!("{}: {e}", w.run));
                assert!(w.run.starts_with(a.name), "{} is not {}", w.run, a.name);
                // The same thing as an MCP call comes back as the same command.
                let Some(call) = as_call(w.run) else { assert!(!a.user_only.is_empty() || w.run.contains("--watch"), "{}", w.run); continue };
                complete(a.command(), &call["arguments"]).unwrap();
                let (x, y) = (Args::parse(&to_argv(a.command(), &call["arguments"]).unwrap()), Args::parse(&argv(w.run)));
                assert_eq!((x.pos.join(" "), &x.kv, BTreeSet::from_iter(&x.flags)), (y.pos.join(" "), &y.kv, BTreeSet::from_iter(&y.flags)), "{}", w.run);
            }
        }
        // Every page can be found, and names a field that a recipe has.
        let mut pages: BTreeSet<&str> = ACTIONS.iter().map(|a| a.guide).chain(FIELDS.iter().map(|f| f.0)).map(|p| p.split('#').next().unwrap()).collect();
        for (page, field, _) in FIELDS {
            assert!(crate::guide::guide(Some(page)).unwrap().starts_with('#') && !crate::guide::goal(page).is_empty(), "{page}");
            for f in field.split(", ").filter(|f| !f.is_empty()) { assert!(gb_core::recipe::TOP_LEVEL_KEYS.contains(&f.split('.').next().unwrap()) || f == "articulation", "{page}: {f}"); }
        }
        for line in crate::guide::guide(None).unwrap().lines().filter(|l| l.starts_with("  ")) { let p = line.split_whitespace().next().unwrap(); assert!(pages.remove(p), "nothing finds the page {p}"); }
        assert!(pages.is_empty(), "{pages:?}");
    }

    #[test]
    fn help_names_every_argument_and_opens_nothing() {
        let all = usage();
        for a in ACTIONS {
            let one = help(&a.name.split(' ').collect::<Vec<_>>()).unwrap();
            for x in a.args() { assert!(one.contains(&x.shown()) && one.replace("\n", " ").contains(x.does.split(' ').next().unwrap()), "{} {}", a.name, x.name); }
            assert!(all.contains(&format!("  {}", a.name)) && one.len() < all.len() / 2, "{}", a.name);
        }
        assert!(help(&["motion"]).unwrap().contains("motion mend") && help(&["motion", "none"]).unwrap_err().to_string().contains("clear, mend"));
        assert!(help(&["moton"]).unwrap_err().to_string().contains("Perhaps motion"));
    }

    #[test]
    fn what_is_missing_or_not_there_is_named() {
        let no = |run: &str| accept(&argv(run)).unwrap_err().to_string();
        assert!(no("motion mend r.json --clip walk").contains("motion mend needs --bone BONE or --between A,B"));
        assert!(no("motion clear r.json").contains("--clip NAME") && no("render --out d").contains("RECIPE or --glb FILE"));
        assert!(no("motion men r.json").contains("motion has no action \"men\". It has list") && no("motion").contains("motion needs an action"));
        let call = |tool: &str, args: Value| complete(tool, &args).and_then(|_| to_argv(tool, &args)).unwrap_err().to_string();
        assert!(call("motion", json!({"action": "mend", "recipe": "r"})).contains("needs clip, bone or between"));
        assert!(call("motion", json!({"action": "audit", "glb": "a.glb", "gap": 1})).contains("motion audit has no argument gap. It takes glb"));
        assert!(call("kept", json!({"recipe": "r", "id": "1", "override": true})).contains("the user's decision"));
        assert!(call("try", json!({"recipe": "r", "watch": true})).contains("never returns"));
        assert!(call("motion", json!({"action": "samples", "glb": "a", "out": "b"})).contains("not an MCP tool"));
        assert_eq!(to_argv("surface", &json!({"recipe": "r", "x": 2.0, "y": -0.5, "z": 0})).unwrap(), ["surface", "r", "2", "-0.5", "0"]);
        assert!(call("nothing", json!({})).contains("unknown command"));
    }

    fn found(q: &str) -> Vec<String> { find(q, 5, None, None).unwrap()["found"].as_array().unwrap().iter().map(|r| r["action"].as_str().or(r["page"].as_str()).unwrap().to_string()).collect() }

    #[test]
    fn a_problem_leads_to_its_tool() {
        for (q, tool) in [("shoulder goes flat", "rig pose"), ("feet drift in stance", "motion audit"), ("flipper intersects body", "motion touch"), ("silhouette differs from the photo", "reference compare"), ("mesh tears", "motion deform"),
            ("need to inspect a joint", "rig inspect"), ("recover a kept version", "kept"), ("the horn is buried in the head", "mount review"), ("loop pops at the seam", "inspect"), ("preview is too slow", "try"), ("too many triangles", "build"),
            ("make the belly jiggle", "loose"), ("fit landmarks from a photo", "rig fit"), ("see which clips it can play", "motion list"), ("list generators", "describe"), ("sculpt fur in blender", "blender"), ("record an mp4", "video")] {
            let f = found(q);
            assert!(f.iter().take(3).any(|x| x == tool), "{q}: {f:?}");
        }
        // Named, it comes first. What measures comes ahead of what repairs.
        for a in ACTIONS { assert_eq!(found(a.name)[0], a.name); }
        let f = found("collapsed shoulder");
        let at = |n: &str| f.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} in {f:?}"));
        assert!(at("rig pose") < at("motion mend") && at("motion deform") < at("motion mend"));
        let f = found("push the limb out of the body");
        assert!(f.iter().position(|x| x == "motion touch") < f.iter().position(|x| x == "motion clear"), "{f:?}");
        // Nothing fits, or too little is said.
        let v = find("zebra quantum", 5, None, None).unwrap();
        assert!(v["found"].as_array().unwrap().is_empty() && v["next"].as_str().unwrap().contains("Nothing fits"));
        assert!(found("the").is_empty() || find("the", 5, None, None).is_ok());
        assert!(find("feet", 5, Some("nothing"), None).is_err() && find("feet", 0, None, None).is_err());
        for r in find("clip", 20, Some("measure"), Some("glb")).unwrap()["found"].as_array().unwrap() { assert!(r["kind"] == "measure" && r["takes"].as_str().unwrap().contains("GLB"), "{r}"); }
        let index = find("", 5, None, None).unwrap();
        for a in ACTIONS { assert!(index["index"].as_array().unwrap().iter().any(|g| g["actions"].as_array().unwrap().iter().any(|x| x == a.name))); }
        assert!(find_text(&index).len() < 2000);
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
        assert!(motion["lod"]["type"] == "string" && motion["ends"]["enum"] == json!(["keep", "free"]) && motion["action"]["description"].as_str().unwrap().contains("mend needs recipe, clip, bone or between"));
        assert!(tools.iter().all(|t| t["name"] != "mcp"));
    }
}
