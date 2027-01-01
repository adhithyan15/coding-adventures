//! Parsing one request line into a [`Request`].
//!
//! Every check that does not need the board happens here, so a request that
//! reaches the board is already well formed and within the limits.

use crate::assembly;
use crate::response::{clip, Failure};
use crate::{MAX_INSTRUCTION_BUDGET, MAX_MODULE_BYTES, MAX_PROGRAM_ID};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Hello,
    Caps,
    Upload {
        program_id: u16,
        module: Vec<u8>,
    },
    Run {
        program_id: u16,
        budget: u32,
        /// Run to the end before answering (BVM04h section 4).
        foreground: bool,
    },
    Clock,
    Stop,
    Ping,
    Reset,
    Quit,
}

impl Request {
    pub fn verb(&self) -> &'static str {
        match self {
            Self::Hello => "hello",
            Self::Caps => "caps",
            Self::Upload { .. } => "upload",
            Self::Run { .. } => "run",
            Self::Clock => "clock",
            Self::Stop => "stop",
            Self::Ping => "ping",
            Self::Reset => "reset",
            Self::Quit => "quit",
        }
    }
}

pub fn parse(line: &[u8]) -> Result<Request, Failure> {
    let text = std::str::from_utf8(line)
        .map_err(|_| Failure::new("request", "invalid_utf8", "the line is not UTF-8"))?;
    let words: Vec<&str> = text.split([' ', '\t']).filter(|w| !w.is_empty()).collect();
    let Some((&verb, arguments)) = words.split_first() else {
        return Err(Failure::new("request", "empty_request", "blank line"));
    };
    match verb {
        "hello" => bare(Request::Hello, arguments),
        "caps" => bare(Request::Caps, arguments),
        "stop" => bare(Request::Stop, arguments),
        "ping" => bare(Request::Ping, arguments),
        "clock" => bare(Request::Clock, arguments),
        "reset" => bare(Request::Reset, arguments),
        "quit" => bare(Request::Quit, arguments),
        "upload" => parse_upload(arguments),
        "run" => parse_run(arguments),
        other => Err(Failure::new("request", "unknown_request", clip(other))),
    }
}

fn bare(request: Request, arguments: &[&str]) -> Result<Request, Failure> {
    if arguments.is_empty() {
        Ok(request)
    } else {
        Err(Failure::new(
            request.verb(),
            "bad_arguments",
            "this request takes no arguments",
        ))
    }
}

/// A decimal number within `1..=max`.
fn bounded(verb: &'static str, what: &str, text: &str, max: u32) -> Result<u32, Failure> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Failure::new(
            verb,
            "bad_number",
            format!("{what} must be a decimal number"),
        ));
    }
    match text.parse::<u32>() {
        Ok(value) if (1..=max).contains(&value) => Ok(value),
        // Digits that overflow `u32` are out of range too.
        _ => Err(Failure::new(
            verb,
            "out_of_range",
            format!("{what} must be 1..{max}"),
        )),
    }
}

fn program_id(verb: &'static str, text: &str) -> Result<u16, Failure> {
    // `bounded` has already limited the value to `u16`.
    bounded(verb, "program_id", text, u32::from(MAX_PROGRAM_ID)).map(|id| id as u16)
}

fn parse_upload(arguments: &[&str]) -> Result<Request, Failure> {
    let usage = || {
        Failure::new(
            "upload",
            "bad_arguments",
            "usage: upload <program_id> hex <bytes> | asm <word> ...",
        )
    };
    let [id, form, rest @ ..] = arguments else {
        return Err(usage());
    };
    let program_id = program_id("upload", id)?;
    let module = match (*form, rest) {
        ("hex", [bytes]) => {
            let module = decode_hex(bytes)?;
            assembly::check_module(&module)?;
            module
        }
        ("asm", words) => assembly::assemble(words)?,
        _ => return Err(usage()),
    };
    Ok(Request::Upload { program_id, module })
}

fn parse_run(arguments: &[&str]) -> Result<Request, Failure> {
    let (id, budget, foreground) = match arguments {
        [id, budget] => (id, budget, false),
        [id, budget, "foreground"] => (id, budget, true),
        _ => {
            return Err(Failure::new(
                "run",
                "bad_arguments",
                "usage: run <program_id> <instruction_budget> [foreground]",
            ))
        }
    };
    Ok(Request::Run {
        program_id: program_id("run", id)?,
        budget: bounded("run", "instruction_budget", budget, MAX_INSTRUCTION_BUDGET)?,
        foreground,
    })
}

fn decode_hex(text: &str) -> Result<Vec<u8>, Failure> {
    let bad = || Failure::new("upload", "bad_hex", "expected pairs of hex digits");
    if text.len() > MAX_MODULE_BYTES * 2 {
        return Err(Failure::new(
            "upload",
            "module_too_large",
            format!("the limit is {MAX_MODULE_BYTES} bytes"),
        ));
    }
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    // All ASCII, so slicing every two bytes cannot split a character.
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).map_err(|_| bad()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(line: &str) -> (&'static str, &'static str) {
        let failure = parse(line.as_bytes()).unwrap_err();
        (failure.verb, failure.kind)
    }

    #[test]
    fn every_bare_request_parses_and_refuses_arguments() {
        for (line, request) in [
            ("hello", Request::Hello),
            ("caps", Request::Caps),
            ("stop", Request::Stop),
            ("ping", Request::Ping),
            ("clock", Request::Clock),
            ("reset", Request::Reset),
            ("quit", Request::Quit),
        ] {
            assert_eq!(parse(line.as_bytes()), Ok(request.clone()));
            assert_eq!(request.verb(), line);
            assert_eq!(
                kind(&format!("{line} now")),
                (request.verb(), "bad_arguments")
            );
        }
        assert_eq!(parse(b" \tping\t "), Ok(Request::Ping));
    }

    #[test]
    fn line_level_mistakes_are_attributed_to_no_verb() {
        assert_eq!(kind(""), ("request", "empty_request"));
        assert_eq!(kind("   "), ("request", "empty_request"));
        assert_eq!(kind("PING"), ("request", "unknown_request"));
        assert_eq!(parse(&[0xFF]).unwrap_err().kind, "invalid_utf8");
    }

    #[test]
    fn run_ranges_are_exact() {
        assert_eq!(
            parse(b"run 65534 10000000"),
            Ok(Request::Run {
                program_id: 65534,
                budget: 10_000_000,
                foreground: false
            })
        );
        assert_eq!(
            parse(b"run 2 3 foreground"),
            Ok(Request::Run {
                program_id: 2,
                budget: 3,
                foreground: true
            })
        );
        assert_eq!(kind("run 1 1 background"), ("run", "bad_arguments"));
        assert_eq!(kind("run 1 1 foreground x"), ("run", "bad_arguments"));
        for line in [
            "run 0 1",
            "run 65535 1",
            "run 1 0",
            "run 1 10000001",
            "run 1 99999999999999999999",
        ] {
            assert_eq!(kind(line), ("run", "out_of_range"), "{line}");
        }
        for line in ["run x 1", "run 1 +1", "run 1 -1"] {
            assert_eq!(kind(line), ("run", "bad_number"), "{line}");
        }
        assert_eq!(kind("run 1"), ("run", "bad_arguments"));
    }

    #[test]
    fn upload_accepts_hex_and_asm_and_refuses_the_rest() {
        let parsed = parse(b"upload 7 asm halt").unwrap();
        let Request::Upload { program_id, module } = &parsed else {
            panic!("not an upload")
        };
        assert_eq!((*program_id, parsed.verb()), (7, "upload"));
        let hex: String = module.iter().map(|byte| format!("{byte:02X}")).collect();
        assert_eq!(
            parse(format!("upload 7 hex {hex}").as_bytes()),
            Ok(parsed.clone())
        );
        assert_eq!(kind("upload"), ("upload", "bad_arguments"));
        assert_eq!(kind("upload 1 hex"), ("upload", "bad_arguments"));
        assert_eq!(kind("upload 1 hex aa bb"), ("upload", "bad_arguments"));
        assert_eq!(kind("upload 1 bin aa"), ("upload", "bad_arguments"));
        assert_eq!(kind("upload 0 asm halt"), ("upload", "out_of_range"));
        assert_eq!(kind("upload 1 hex abc"), ("upload", "bad_hex"));
        assert_eq!(kind("upload 1 hex zz"), ("upload", "bad_hex"));
        assert_eq!(kind("upload 1 hex \u{e9}"), ("upload", "bad_hex"));
        assert_eq!(kind("upload 1 hex 00"), ("upload", "invalid_module"));
        let long = format!("upload 1 hex {}", "0".repeat(MAX_MODULE_BYTES * 2 + 2));
        assert_eq!(kind(&long), ("upload", "module_too_large"));
    }
}
