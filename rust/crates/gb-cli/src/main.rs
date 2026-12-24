//! `globberator`: every command but `help` and `guide` prints JSON on stdout; errors print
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

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if matches!(argv.first().map(String::as_str), Some("--version" | "-V")) {
        println!("globberator {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if argv.is_empty() || argv[0] == "--help" || argv[0] == "help" {
        println!("{}", gb_tools::cmd::USAGE);
        std::process::exit(if argv.is_empty() { 2 } else { 0 });
    }
    // A page to read, not a result to parse.
    if argv[0] == "guide" {
        match gb_tools::guide::guide(Some(&argv[1..].join(" "))) {
            Ok(page) => print!("{page}"),
            Err(e) => { eprintln!("{}", error_json(&e)); std::process::exit(1); }
        }
        return;
    }
    if argv[0] == "mcp" {
        if let Err(e) = mcp::serve() { eprintln!("{}", serde_json::json!({"error": e.to_string()})); std::process::exit(1); }
        return;
    }
    match gb_tools::cmd::dispatch(&argv) {
        Ok(v) => println!("{}", gb_tools::jsfmt::pretty(&v)),
        Err(e) => {
            eprintln!("{}", error_json(&e));
            std::process::exit(1);
        }
    }
}
