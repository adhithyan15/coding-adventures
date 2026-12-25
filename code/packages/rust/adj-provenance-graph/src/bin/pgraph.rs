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
use cli::Cli;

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

fn run(cli: &Cli, argv: &[String]) -> Result<ExitCode, String> {
    let args = cli.parse(argv)?;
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
    let schema = Schema::from_json(&read_capped(&args.schema, MAX_SCHEMA + 1)?)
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

    let doc_path = args.doc.as_deref().expect("the command line has --doc");
    let graph_path = args.graph.as_deref().expect("the command line has --graph");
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
            let atom = args.atom.as_deref().expect("the command line has --atom");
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
    // The spec is compiled in, so this fails only if the build is wrong.
    let cli = match Cli::new(SPEC) {
        Ok(cli) => cli,
        Err(message) => {
            eprintln!("pgraph: {message}");
            return ExitCode::from(2);
        }
    };
    let usage = cli.usage();
    let Ok(argv) = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<Result<Vec<String>, _>>()
    else {
        eprintln!("pgraph: arguments must be UTF-8\n{usage}");
        return ExitCode::from(2);
    };
    if argv.first().map(String::as_str) == Some("--help") || argv.is_empty() {
        println!("{usage}");
        return if argv.is_empty() {
            ExitCode::from(2)
        } else {
            ExitCode::SUCCESS
        };
    }
    match run(&cli, &argv) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("pgraph: {message}\n{usage}");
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
        let cli = Cli::new(SPEC).unwrap();
        let parse = |s: &str| cli.parse(&args(s));
        let a = parse("lower --schema s --doc d --graph g --atom c0").unwrap();
        assert_eq!((a.command.as_str(), a.schema.as_str()), ("lower", "s"));
        assert_eq!(
            (a.doc.as_deref(), a.graph.as_deref(), a.atom.as_deref()),
            (Some("d"), Some("g"), Some("c0"))
        );
        assert!(parse("batch --schema s").is_ok());
        assert!(parse("verify --schema s --doc d --graph g").is_ok());
        for bad in [
            "",
            "verify --doc d --graph g",
            "verify --schema s --doc d",
            "verify --schema s --doc d --graph g --atom c0",
            "lower --schema s --doc d --graph g",
            "batch --schema s --doc d",
            "batch --schema s --graph g",
            "bogus --schema s",
            "verify --schema s --schema t --doc d --graph g",
            "verify --schema",
            "verify --schema s --colour red",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    /// Values go through cli-builder byte for byte, including ones it would
    /// read as flags or refuse as empty if they stood alone.
    #[test]
    fn values_reach_the_program_unchanged() {
        let cli = Cli::new(SPEC).unwrap();
        for value in [
            "",
            "v",
            "vv",
            "-",
            "--",
            "-h",
            "--help",
            "--doc",
            "--schema=x",
            "=",
            "a=b",
            "lower",
            "two words",
            "line\nbreak",
            "\u{e9}",
        ] {
            let argv: Vec<String> = [
                "lower", "--schema", value, "--doc", value, "--graph", value, "--atom", value,
            ]
            .map(String::from)
            .to_vec();
            let a = cli.parse(&argv).unwrap();
            assert_eq!(a.command, "lower", "{value:?}");
            assert_eq!(a.schema, value);
            assert_eq!(a.doc.as_deref(), Some(value));
            assert_eq!(a.graph.as_deref(), Some(value));
            assert_eq!(a.atom.as_deref(), Some(value));
        }
    }

    /// The usage text and what is required both come from the injected spec.
    #[test]
    fn the_spec_drives_usage_and_requirements() {
        let cli = Cli::new(
            r#"{"cli_builder_spec_version":"1.0","name":"p","description":"d",
                "builtin_flags":{"help":false,"version":false},
                "commands":[{"id":"go","name":"go","description":"from a pipe",
                "flags":[{"id":"schema","long":"schema","description":"s","type":"string",
                "value_name":"FILE","required":true}]}]}"#,
        )
        .unwrap();
        assert_eq!(cli.usage(), "usage:\n  p go --schema FILE   (from a pipe)");
        assert_eq!(cli.parse(&args("go")).unwrap_err(), "--schema is required");
        assert_eq!(
            cli.parse(&args("go --atom a")).unwrap_err(),
            "unknown argument \"--atom\""
        );
        assert!(Cli::new("{}").is_err());
        let unread = SPEC.replacen("\"long\": \"schema\"", "\"long\": \"strict\"", 1);
        assert_eq!(
            Cli::new(&unread).err().unwrap(),
            "the spec declares --strict, which pgraph never reads"
        );
        let renamed = SPEC.replacen("\"id\": \"doc\"", "\"id\": \"document\"", 1);
        assert_eq!(
            Cli::new(&renamed).err().unwrap(),
            "the spec declares --doc, which pgraph never reads"
        );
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
