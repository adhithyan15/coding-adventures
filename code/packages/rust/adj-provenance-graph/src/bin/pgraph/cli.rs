//! # The command line, declared in `pgraph.json` and parsed by `cli-builder`
//!
//! The shape of `pgraph`'s command line (its commands and the flags each
//! takes) is data: a cli-builder spec. cli-builder does the parsing, writes
//! the `--help` and `--version` text and words every usage error. This module
//! only turns its answer into [`Outcome`]. It is pure: the spec text and the
//! arguments come in as parameters, and nothing here touches the host.

use cli_builder::types::ParserOutput;
use cli_builder::{load_spec_from_str, Parser};

/// A command and the flag values it was given. The spec marks each flag a
/// command takes as required, so a value is absent only for a flag the
/// command does not take.
#[derive(Debug)]
pub struct Args {
    pub command: String,
    pub schema: Option<String>,
    pub doc: Option<String>,
    pub graph: Option<String>,
    pub atom: Option<String>,
}

/// What a command line asks for.
#[derive(Debug)]
pub enum Outcome {
    /// Run a command.
    Run(Args),
    /// Print this text (help or version) and succeed.
    Print(String),
}

/// Parse `argv`, program name first, against the spec. The error is the whole
/// text to print on stderr.
pub fn parse(spec_json: &str, argv: &[String]) -> Result<Outcome, String> {
    let spec = load_spec_from_str(spec_json).map_err(|e| e.to_string())?;
    let parsed = match Parser::new(spec).parse(argv).map_err(|e| e.to_string())? {
        ParserOutput::Help(help) => return Ok(Outcome::Print(help.text)),
        ParserOutput::Version(v) => return Ok(Outcome::Print(format!("{}\n", v.version))),
        ParserOutput::Parse(parsed) => parsed,
    };
    // cli-builder accepts a line with no command; pgraph has nothing to do then.
    let Some(command) = parsed.command_path.get(1).cloned() else {
        return Err("pgraph: a command is required (see pgraph --help)".to_string());
    };
    let value = |id: &str| {
        parsed
            .flags
            .get(id)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    Ok(Outcome::Run(Args {
        command,
        schema: value("schema"),
        doc: value("doc"),
        graph: value("graph"),
        atom: value("atom"),
    }))
}
