//! `globberator`: every command but `help` and `find` prints JSON on stdout; errors print
//! {"error": ...} on stderr and exit non-zero. `globberator mcp` serves the
//! same commands as MCP tools over stdio.
mod mcp;
#[cfg(test)]
#[path = "../../gb-tools/tests/common/bodies.rs"]
mod bodies;

fn error_json(error: &anyhow::Error) -> serde_json::Value {
    let mut result = serde_json::json!({"error": format!("{error:#}")});
    if let Some(diagnostic) = error.downcast_ref::<gb_core::diagnostic::Diagnostic>() {
        result["diagnostic"] = serde_json::json!(diagnostic);
    }
    result
}

/// Only file integrity and explicitly requested readable clips determine the
/// diagnostic command's failure. Valid files unsupported by the renderer are
/// distinct from malformed files.
fn validation_failed(report: &serde_json::Value) -> bool {
    report["valid"] != true || report["requiredClipsReadable"] != true
}

/// What `help` and `find` print, and `--help` after any command. It opens no file.
fn page(argv: &[String]) -> Option<anyhow::Result<String>> {
    use gb_tools::{actions, cmd::Args};
    if let Some(at) = argv.iter().position(|a| a == "--help" || a == "-h") {
        // Any files named before it say nothing about which action.
        let words: Vec<&str> = argv[..at].iter().map(String::as_str).collect();
        return Some(actions::help(&words[..actions::action(&words).map_or(words.len(), |a| a.1)]));
    }
    match argv[0].as_str() {
        "help" => Some(actions::help(&argv[1..].iter().flat_map(|a| a.split_whitespace()).collect::<Vec<_>>())),
        "find" if !Args::parse(&argv[1..]).flag("json") => Some(gb_tools::cmd::dispatch(argv).map(|v| actions::find_text(&v))),
        _ => None,
    }
}

/// CLI result output only: a reader closing its pipe is a normal stop.
/// Flush explicitly so errors from buffered stdout are not lost.
fn stdout_line(value: impl std::fmt::Display) {
    use std::io::{self, Write};
    let result = {
        let mut out = io::stdout().lock();
        writeln!(out, "{value}").and_then(|_| out.flush())
    };
    if let Err(e) = result {
        if e.kind() == io::ErrorKind::BrokenPipe { std::process::exit(0); }
        eprintln!("{}", error_json(&anyhow::Error::from(e).context("write stdout")));
        std::process::exit(1);
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if matches!(argv.first().map(String::as_str), Some("--version" | "-V")) {
        stdout_line(format_args!("globberator {}", env!("CARGO_PKG_VERSION")));
        return;
    }
    if argv.is_empty() { stdout_line(gb_tools::actions::usage()); std::process::exit(2); }
    // To read, not a result to parse.
    if let Some(page) = page(&argv) {
        match page {
            Ok(page) => stdout_line(page.trim_end()),
            Err(e) => { eprintln!("{}", error_json(&e)); std::process::exit(1); }
        }
        return;
    }
    if argv[0] == "mcp" {
        if let Err(e) = gb_core::file_access::initialize_mcp(&argv[1..]).map_err(anyhow::Error::from).and_then(|_| mcp::serve()) { eprintln!("{}", serde_json::json!({"error": e.to_string()})); std::process::exit(1); }
        return;
    }
    if argv[0] == "keep" && argv.len()==3 && argv[1]=="--check" {
        if let Err(e) = gb_core::file_access::initialize_worker() { eprintln!("{}", serde_json::json!({"error": e.to_string()})); std::process::exit(1); }
    }
    match gb_tools::cmd::dispatch(&argv) {
        Ok(v) => {
            let invalid = argv[0] == "validate" && validation_failed(&v);
            if argv[0]=="check" && v["report"].is_string() && v["findings"].is_null() {
                stdout_line(gb_tools::jsfmt::normalize(v).to_string());
            } else { stdout_line(gb_tools::jsfmt::pretty(&v)); }
            if invalid { std::process::exit(1); }
        },
        Err(e) => {
            eprintln!("{}", error_json(&e));
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `--help` after a command is that command's help, whatever file is named, and nothing is opened.
    #[test]
    fn help_is_for_the_command_it_follows() {
        let ask = |s: &str| page(&s.split(' ').map(String::from).collect::<Vec<_>>());
        for s in ["motion mend --help", "motion mend none.json --clip a --help", "help motion mend", "motion mend -h"] { assert!(ask(s).unwrap().unwrap().contains("--bone BONE"), "{s}"); }
        assert!(ask("try none.json --help").unwrap().unwrap().contains("--paths"));
        assert_eq!(ask("--help").unwrap().unwrap(), gb_tools::actions::usage());
        assert!(ask("find feet slide").unwrap().unwrap().contains("motion audit") && ask("find feet slide --json").is_none());
        assert!(ask("guide --help").unwrap().is_err() && ask("find --help").unwrap().unwrap().contains("--reads"));
        assert!(ask("moton --help").unwrap().is_err() && ask("try none.json").is_none());
    }
}
