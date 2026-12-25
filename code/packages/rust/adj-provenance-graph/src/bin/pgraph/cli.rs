//! # The command line, declared in `pgraph.json` and parsed by `cli-builder`
//!
//! The shape of `pgraph`'s command line (its commands, the flags each takes,
//! the placeholder each flag shows) is data: a cli-builder spec. This module
//! turns an argument list into [`Args`] against that spec, and renders the
//! usage text from it. It is pure: the spec text and the arguments come in as
//! parameters, and nothing here touches the host.
//!
//! ## Why there is an admission pass in front of cli-builder
//!
//! `pgraph` has a narrower grammar than cli-builder's GNU-style default, and
//! fixed error messages that scripts and tests may depend on:
//!
//! | argument list          | `pgraph`                      | cli-builder alone      |
//! |------------------------|-------------------------------|------------------------|
//! | `verify --schema=s`    | unknown argument              | accepts it             |
//! | `--schema s verify`    | unknown argument `"s"`        | accepts it             |
//! | `--schema --help`      | the file named `--help`       | the same               |
//! | `--schema ""`          | the file named `""`           | refuses an empty value |
//! | first of many mistakes | only that one                 | all of them            |
//!
//! So [`Cli::parse`] works in two steps.
//!
//! 1. **Admit.** Accept only `COMMAND (--flag VALUE)*`, with the flags and
//!    what each command requires read from the spec, and refuse everything
//!    else with `pgraph`'s own message.
//! 2. **Parse.** Give the admitted line to cli-builder's parser, each pair
//!    written as one `--flag=vVALUE` token. The inline form means a value can
//!    never be read as a flag, and the `v` mark means it is never empty. What
//!    cli-builder returns is what `pgraph` runs.
//!
//! If the two steps ever disagreed, the second would fail and the program
//! would exit 2: it fails closed.

use cli_builder::types::{CliSpec, CommandDef, ParserOutput};
use cli_builder::{load_spec_from_str, Parser};

/// Put before every value on its way through cli-builder, and removed after.
const MARK: char = 'v';

/// The flags [`Args`] has a field for.
const FIELDS: [&str; 4] = ["schema", "doc", "graph", "atom"];

/// The parsed command line.
#[derive(Debug)]
pub struct Args {
    pub command: String,
    pub schema: String,
    pub doc: Option<String>,
    pub graph: Option<String>,
    pub atom: Option<String>,
}

/// A command line described by one cli-builder spec.
pub struct Cli {
    spec: CliSpec,
    parser: Parser,
}

/// The long names of the flags `command` declares, in the spec's order.
fn longs(command: &CommandDef) -> impl Iterator<Item = &str> {
    command.flags.iter().filter_map(|f| f.long.as_deref())
}

fn declares(command: &CommandDef, long: &str) -> bool {
    longs(command).any(|l| l == long)
}

impl Cli {
    /// Load and validate the spec text. A flag with no field in [`Args`]
    /// would be accepted and then ignored, so such a spec is refused.
    pub fn new(spec_json: &str) -> Result<Cli, String> {
        let spec = load_spec_from_str(spec_json).map_err(|e| e.to_string())?;
        // Values are read back by a flag's id and arguments are matched by its
        // long name, so the two must be the same word, and one Args holds.
        if let Some(flag) = spec
            .commands
            .iter()
            .flat_map(|c| &c.flags)
            .find(|f| f.long.as_deref() != Some(&f.id) || !FIELDS.contains(&f.id.as_str()))
        {
            let long = flag.long.as_deref().unwrap_or(&flag.id);
            return Err(format!(
                "the spec declares --{long}, which pgraph never reads"
            ));
        }
        let parser = Parser::new(spec.clone());
        Ok(Cli { spec, parser })
    }

    /// The usage text, one line per command:
    ///
    /// ```text
    ///   usage:
    ///     <name> <command> --flag VALUE_NAME ...
    /// ```
    ///
    /// A command that takes no `--doc` reads its input some other way, so its
    /// line ends with its description, which says how.
    pub fn usage(&self) -> String {
        let width = self.spec.commands.iter().map(|c| c.name.len()).max();
        let width = width.unwrap_or(0);
        let mut out = String::from("usage:");
        for command in &self.spec.commands {
            out.push_str(&format!("\n  {} {:<width$}", self.spec.name, command.name));
            for flag in &command.flags {
                let long = flag.long.as_deref().unwrap_or_default();
                let value = flag.value_name.as_deref().unwrap_or_default();
                out.push_str(&format!(" --{long} {value}"));
            }
            if !declares(command, "doc") {
                out.push_str(&format!("   ({})", command.description));
            }
        }
        out
    }

    /// Parse `argv` (without the program name). The error is the message to
    /// print after `pgraph: `.
    ///
    /// The checks run in a fixed order, and the first failure wins: each
    /// argument after the command, then the flags every command needs, then
    /// the command's name, then `--doc` and `--graph`, then `--atom`.
    pub fn parse(&self, argv: &[String]) -> Result<Args, String> {
        let (command, rest) = argv.split_first().ok_or("no command")?;
        let commands = &self.spec.commands;
        let mut pairs: Vec<(&str, &str)> = Vec::new();
        let mut it = rest.iter();
        while let Some(token) = it.next() {
            // A flag is known if any command declares it; whether this one
            // takes it is checked below, with a message of its own.
            let long = token
                .strip_prefix("--")
                .filter(|l| commands.iter().any(|c| declares(c, l)))
                .ok_or_else(|| format!("unknown argument {token:?}"))?;
            let value = it.next().ok_or_else(|| format!("{token} needs a value"))?;
            if pairs.iter().any(|(seen, _)| *seen == long) {
                return Err(format!("{token} given twice"));
            }
            pairs.push((long, value));
        }
        let given = |long: &str| pairs.iter().any(|(seen, _)| *seen == long);

        // Flags that every command declares are needed whatever the command
        // is, so their absence is reported before an unknown command.
        if let Some(first) = commands.first() {
            for long in longs(first) {
                if commands.iter().all(|c| declares(c, long)) && !given(long) {
                    return Err(format!("--{long} is required"));
                }
            }
        }
        let declared = commands
            .iter()
            .find(|c| c.name == *command)
            .ok_or_else(|| format!("unknown command {command:?}"))?;

        // --doc and --graph come together or not at all.
        let wants_inputs = declares(declared, "doc");
        if wants_inputs && !(given("doc") && given("graph")) {
            return Err(format!("{command} takes --doc and --graph"));
        }
        if !wants_inputs && (given("doc") || given("graph")) {
            return Err(format!("{command} takes neither --doc nor --graph"));
        }
        match (declares(declared, "atom"), given("atom")) {
            (true, false) => return Err(format!("{command} requires --atom")),
            (false, true) => return Err(format!("{command} does not take --atom")),
            _ => {}
        }

        self.parse_admitted(&declared.name, &pairs)
    }

    /// Hand an admitted line to cli-builder and read the result back.
    fn parse_admitted(&self, command: &str, pairs: &[(&str, &str)]) -> Result<Args, String> {
        let mut line = vec![self.spec.name.clone(), command.to_string()];
        line.extend(
            pairs
                .iter()
                .map(|(long, value)| format!("--{long}={MARK}{value}")),
        );
        let parsed = match self.parser.parse(&line).map_err(|e| e.to_string())? {
            ParserOutput::Parse(parsed) => parsed,
            // Unreachable: the spec turns --help and --version off.
            _ => return Err("the command line was not parsed".to_string()),
        };
        let value = |id: &str| {
            parsed
                .flags
                .get(id)
                .and_then(|v| v.as_str())
                .and_then(|v| v.strip_prefix(MARK))
                .map(str::to_string)
        };
        Ok(Args {
            command: parsed
                .command_path
                .get(1)
                .cloned()
                .ok_or("the command line named no command")?,
            schema: value("schema").ok_or("--schema is required")?,
            doc: value("doc"),
            graph: value("graph"),
            atom: value("atom"),
        })
    }
}
