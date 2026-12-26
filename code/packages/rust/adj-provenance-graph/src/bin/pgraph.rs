//! # `pgraph`: the provenance-graph executable (ADJ-PROVENANCE-GRAPH 10.1)
//!
//! This is the application boundary (CLAUDE.md 16 to 18): the only place in
//! the crate that touches the host. It reads the files named on its command
//! line and stdin, and writes stdout and stderr. Everything else is the
//! library, which takes bytes and returns values.
//!
//! ```text
//!   pgraph verify  --schema S --doc D --graph G            JSON report; exit 0 if ok, 1 if not
//!   pgraph canon   --schema S --doc D --graph G            the canonical PG-JSON of a verified graph
//!   pgraph lower   --schema S --doc D --graph G --atom A   the Adj-Lang node/value/edge facts
//!   pgraph compare --schema S --doc D --graph G --atom A   the cmp/4 facts
//!   pgraph batch   --schema S                              JSON lines in on stdin, one result per line out
//! ```
//!
//! Exit status: 0 success, 1 the graph failed verification (or a batch line
//! was malformed), 2 a usage or I/O error. Each file read is capped before it
//! is read in full: a graph at the PG-JSON size limit plus one byte, a
//! document at the document limit plus one (so the verifier can report V8
//! rather than the reader running out of memory), a schema at 1 MiB plus one
//! (the schema reader refuses more than 1 MiB), and a
//! batch line at 64 MiB.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::{self, BufRead, BufWriter, Read, Write};
use std::process::ExitCode;

use adj_provenance_graph::batch::{batch_line, line_too_long, report_json};
use adj_provenance_graph::compare::{compare, lower_cmp};
use adj_provenance_graph::lower::lower;
use adj_provenance_graph::values::DefaultReader;
use adj_provenance_graph::{verify, Limits, Report, Schema};

#[path = "pgraph/cli.rs"]
mod cli;
use cli::{Args, Outcome};

/// The command line: commands, flags and placeholders (see `pgraph/cli.rs`).
const SPEC: &str = include_str!("pgraph/pgraph.json");

/// `Schema::from_json` refuses files over 1 MiB; reading one byte more than
/// that lets it see an oversize file rather than a silently truncated one.
const MAX_SCHEMA: u64 = 1 << 20;
/// The longest `batch` input line.
const MAX_LINE: usize = 64 << 20;

/// Read at most `cap` bytes of `path`; a longer file is returned cut at
/// `cap`, which the caller sizes one past its own limit so the limit check
/// still sees "too long".
fn read_capped(path: &str, cap: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut buf = Vec::new();
    file.take(cap)
        .read_to_end(&mut buf)
        .map_err(|e| format!("{path}: {e}"))?;
    Ok(buf)
}

/// Read one line (without its newline) of at most `cap` bytes. A longer line
/// is consumed to its end and reported as `Err(())`. `Ok(None)` at EOF.
fn read_line(
    input: &mut impl BufRead,
    line: &mut Vec<u8>,
    cap: usize,
) -> io::Result<Option<Result<(), ()>>> {
    line.clear();
    let mut too_long = false;
    let mut any = false;
    loop {
        let buf = input.fill_buf()?;
        if buf.is_empty() {
            return Ok(if any {
                Some(if too_long { Err(()) } else { Ok(()) })
            } else {
                None
            });
        }
        any = true;
        let (chunk, done) = match buf.iter().position(|b| *b == b'\n') {
            Some(i) => (&buf[..i], i + 1),
            None => (buf, buf.len()),
        };
        if !too_long {
            if line.len() + chunk.len() > cap {
                too_long = true;
                line.clear();
            } else {
                line.extend_from_slice(chunk);
            }
        }
        let newline = done > chunk.len();
        input.consume(done);
        if newline {
            return Ok(Some(if too_long { Err(()) } else { Ok(()) }));
        }
    }
}

/// A flag value the spec requires of the command being run.
fn required<'a>(value: &'a Option<String>, flag: &str) -> Result<&'a str, String> {
    value
        .as_deref()
        .ok_or_else(|| format!("--{flag} is required"))
}

fn run(args: &Args) -> Result<ExitCode, String> {
    // The negative-control build skips V5, so it must never write a graph or
    // facts that could pass for the real build's: `canon`, `lower` and
    // `compare` are refused outright. (`batch` still runs, for the
    // cross-check, with every line marked `"control_build": true`; `verify`
    // writes a report, which is marked the same way.)
    if cfg!(feature = "control-skip-v5")
        && matches!(args.command.as_str(), "canon" | "lower" | "compare")
    {
        return Err(format!(
            "{} is refused in the control-skip-v5 build (it skips V5)",
            args.command
        ));
    }
    let limits = Limits::default();
    let schema = Schema::from_json(&read_capped(
        required(&args.schema, "schema")?,
        MAX_SCHEMA + 1,
    )?)
    .map_err(|e| e.to_string())?;
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let io_err = |e: io::Error| format!("stdout: {e}");

    if args.command == "batch" {
        let stdin = io::stdin();
        let mut input = stdin.lock();
        let mut line = Vec::new();
        let mut malformed = false;
        while let Some(got) =
            read_line(&mut input, &mut line, MAX_LINE).map_err(|e| format!("stdin: {e}"))?
        {
            let result = match got {
                Ok(()) => batch_line(&line, &schema, &limits, &DefaultReader),
                Err(()) => line_too_long(MAX_LINE),
            };
            malformed |= result.starts_with("{\"error\":");
            writeln!(out, "{result}").map_err(io_err)?;
        }
        out.flush().map_err(io_err)?;
        return Ok(if malformed {
            ExitCode::from(1)
        } else {
            ExitCode::SUCCESS
        });
    }

    let doc_path = required(&args.doc, "doc")?;
    let graph_path = required(&args.graph, "graph")?;
    let doc = read_capped(doc_path, limits.max_doc as u64 + 1)?;
    let raw = read_capped(graph_path, limits.max_bytes as u64 + 1)?;
    let report: Report = verify(&raw, &doc, &schema, &limits, &DefaultReader);
    if args.command == "verify" {
        writeln!(out, "{}", report_json(&report)).map_err(io_err)?;
        out.flush().map_err(io_err)?;
        return Ok(if report.ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        });
    }
    let Some(verified) = report.verified.as_ref() else {
        eprintln!("{}", report_json(&report));
        return Ok(ExitCode::from(1));
    };
    match args.command.as_str() {
        "canon" => out.write_all(verified.canonical()).map_err(io_err)?,
        command => {
            let atom = required(&args.atom, "atom")?;
            let facts = if command == "lower" {
                lower(verified, atom)
            } else {
                lower_cmp(atom, &compare(verified))
            }
            .map_err(|e| e.to_string())?;
            for fact in facts {
                writeln!(out, "{fact}").map_err(io_err)?;
            }
        }
    }
    out.flush().map_err(io_err)?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    if cfg!(feature = "control-skip-v5") {
        eprintln!(
            "pgraph: WARNING: built with control-skip-v5, a test-only build that skips check V5"
        );
    }
    let Ok(rest) = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<Result<Vec<String>, _>>()
    else {
        eprintln!("pgraph: arguments must be UTF-8");
        return ExitCode::from(2);
    };
    let mut argv = vec!["pgraph".to_string()];
    argv.extend(rest);
    let args = match cli::parse(SPEC, &argv) {
        Ok(Outcome::Run(args)) => args,
        Ok(Outcome::Print(text)) => {
            print!("{text}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("pgraph: {message}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn argument_parsing() {
        let parse = |s: &str| cli::parse(SPEC, &args(s));
        let Ok(Outcome::Run(a)) = parse("pgraph lower --schema s --doc d --graph g --atom c0")
        else {
            panic!("not parsed");
        };
        assert_eq!(
            (a.command.as_str(), a.schema.as_deref()),
            ("lower", Some("s"))
        );
        assert_eq!(
            (a.doc.as_deref(), a.graph.as_deref(), a.atom.as_deref()),
            (Some("d"), Some("g"), Some("c0"))
        );
        for good in [
            "pgraph batch --schema s",
            "pgraph verify --schema=s --doc=d --graph=g",
        ] {
            assert!(matches!(parse(good), Ok(Outcome::Run(_))), "{good}");
        }
        for print in ["pgraph --help", "pgraph verify -h", "pgraph --version"] {
            assert!(matches!(parse(print), Ok(Outcome::Print(_))), "{print}");
        }
        for bad in [
            "pgraph",
            "pgraph verify --doc d --graph g",
            "pgraph verify --schema s --doc d",
            "pgraph verify --schema s --doc d --graph g --atom c0",
            "pgraph lower --schema s --doc d --graph g",
            "pgraph batch --schema s --doc d",
            "pgraph bogus --schema s",
            "pgraph verify --schema s --schema t --doc d --graph g",
            "pgraph verify --schema",
            "pgraph verify --schema s --colour red",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(cli::parse("{}", &args("pgraph")).is_err());
    }

    /// cli-builder would accept a flag added to the spec and nothing would
    /// read it, so every flag must be one `Args` has a field for, and every
    /// flag a command takes must be required.
    #[test]
    fn the_spec_declares_only_flags_that_are_read() {
        let spec = cli_builder::load_spec_from_str(SPEC).unwrap();
        for flag in spec.commands.iter().flat_map(|c| &c.flags) {
            assert!(
                ["schema", "doc", "graph", "atom"].contains(&flag.id.as_str()),
                "{}",
                flag.id
            );
            assert_eq!(flag.long.as_deref(), Some(flag.id.as_str()));
            assert!(flag.required, "{}", flag.id);
        }
    }

    #[test]
    fn lines_are_capped_and_the_rest_is_skipped() {
        let mut input =
            io::BufReader::with_capacity(4, &b"short\nthis one is too long\nok\nlast"[..]);
        let mut line = Vec::new();
        let mut got = Vec::new();
        while let Some(r) = read_line(&mut input, &mut line, 8).unwrap() {
            got.push(r.map(|()| String::from_utf8(line.clone()).unwrap()));
        }
        assert_eq!(
            got,
            [
                Ok("short".to_string()),
                Err(()),
                Ok("ok".to_string()),
                Ok("last".to_string())
            ]
        );
        let mut input = io::BufReader::new(&b"0123456789"[..]); // a too-long last line without a newline
        assert_eq!(read_line(&mut input, &mut line, 8).unwrap(), Some(Err(())));
        assert_eq!(read_line(&mut input, &mut line, 8).unwrap(), None);
    }
}
