//! `mermaid-to-diagram-ir` — the application boundary of the MD04 bridge.
//!
//! The bridge library is a pure function.  This crate is where host authority
//! lives, and it is deliberately tiny: read at most `max_input_bytes + 1` bytes
//! from stdin or from the one file named on the command line, call
//! [`mermaid_diagram_ir_json::convert`], write the envelope to stdout, and map
//! the status to an exit code.
//!
//! All I/O arrives through the [`Host`] trait, so tests drive the whole CLI
//! with in-memory buffers and `main.rs` is the only place that binds the real
//! standard streams and filesystem.
//!
//! ```text
//! mermaid-to-diagram-ir [--pretty] [FILE]     FILE omitted or "-": stdin
//! exit 0 ok | 1 error | 2 unsupported | 64 usage | 74 I/O or not UTF-8
//! ```

#![forbid(unsafe_code)]

use std::io::{self, Read, Write};

use mermaid_diagram_ir_json::{convert, Bounds, Status};

pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_UNSUPPORTED: i32 = 2;
pub const EXIT_USAGE: i32 = 64;
pub const EXIT_IO: i32 = 74;

const HELP: &str = "\
mermaid-to-diagram-ir - Mermaid (flowchart, stateDiagram) to MD04 JSON Diagram IR

USAGE:
  mermaid-to-diagram-ir [--pretty] [FILE]

  Reads Mermaid from FILE (or stdin when FILE is omitted or '-') and writes one
  JSON envelope to stdout.

EXIT CODES:
  0 ok   1 error   2 unsupported family   64 usage   74 I/O or input not UTF-8";

/// The ambient services the CLI needs, injected by `main`.
pub trait Host {
    /// Open the named file for reading.
    fn open(&self, path: &str) -> io::Result<Box<dyn Read>>;
    fn stdin(&self) -> Box<dyn Read>;
}

/// Run the CLI.  `args` excludes the program name.  Returns the exit code.
pub fn run(
    args: &[String],
    host: &dyn Host,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    let mut pretty = false;
    let mut file: Option<&str> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                let _ = writeln!(stdout, "{HELP}");
                return EXIT_OK;
            }
            "--pretty" => pretty = true,
            "-" => {
                if file.is_some() {
                    return usage(stderr, "more than one input given");
                }
                file = Some("-");
            }
            other if other.starts_with('-') => {
                return usage(stderr, &format!("unknown option '{other}'"));
            }
            other => {
                if file.is_some() {
                    return usage(stderr, "more than one input given");
                }
                file = Some(other);
            }
        }
    }

    let bounds = Bounds::default();
    let reader = match file {
        None | Some("-") => Ok(host.stdin()),
        Some(path) => host.open(path),
    };
    let mut reader = match reader {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(stderr, "mermaid-to-diagram-ir: cannot read input: {e}");
            return EXIT_IO;
        }
    };

    // Read one byte past the limit: enough to know the input is too large,
    // never enough to let a hostile stream exhaust memory.
    let mut buf = Vec::new();
    let limit = bounds.max_input_bytes as u64 + 1;
    if let Err(e) = reader.by_ref().take(limit).read_to_end(&mut buf) {
        let _ = writeln!(stderr, "mermaid-to-diagram-ir: cannot read input: {e}");
        return EXIT_IO;
    }

    let source = if buf.len() > bounds.max_input_bytes {
        // Oversized: the library refuses on length alone.  A cut in the middle
        // of a UTF-8 sequence must not turn that into a decoding failure, so
        // decode lossily (replacement characters only ever lengthen it).
        String::from_utf8_lossy(&buf).into_owned()
    } else {
        match String::from_utf8(buf) {
            Ok(s) => s,
            Err(_) => {
                let _ = writeln!(stderr, "mermaid-to-diagram-ir: input is not valid UTF-8");
                return EXIT_IO;
            }
        }
    };

    let conversion = convert(&source, &bounds);
    let text = if pretty {
        &conversion.pretty
    } else {
        &conversion.json
    };
    if let Err(e) = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        let _ = writeln!(stderr, "mermaid-to-diagram-ir: cannot write output: {e}");
        return EXIT_IO;
    }
    match conversion.status {
        Status::Ok => EXIT_OK,
        Status::Error => EXIT_ERROR,
        Status::Unsupported => EXIT_UNSUPPORTED,
    }
}

fn usage(stderr: &mut dyn Write, message: &str) -> i32 {
    let _ = writeln!(stderr, "mermaid-to-diagram-ir: {message}\n\n{HELP}");
    EXIT_USAGE
}
