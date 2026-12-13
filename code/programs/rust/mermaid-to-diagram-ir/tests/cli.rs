//! Drives the whole CLI through an in-memory `Host`: no process, no real
//! files, no real standard streams.

use std::io::{self, Cursor, Read};

use mermaid_to_diagram_ir::{
    run, Host, EXIT_ERROR, EXIT_IO, EXIT_OK, EXIT_UNSUPPORTED, EXIT_USAGE,
};

struct FakeHost {
    stdin: Vec<u8>,
    file: Option<(&'static str, Vec<u8>)>,
}

impl Host for FakeHost {
    fn open(&self, path: &str) -> io::Result<Box<dyn Read>> {
        match &self.file {
            Some((name, bytes)) if *name == path => Ok(Box::new(Cursor::new(bytes.clone()))),
            _ => Err(io::Error::new(io::ErrorKind::NotFound, "no such file")),
        }
    }

    fn stdin(&self) -> Box<dyn Read> {
        Box::new(Cursor::new(self.stdin.clone()))
    }
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

fn exec(args: &[&str], host: &FakeHost) -> Run {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, host, &mut out, &mut err);
    Run {
        code,
        stdout: String::from_utf8(out).unwrap(),
        stderr: String::from_utf8(err).unwrap(),
    }
}

fn stdin(text: &[u8]) -> FakeHost {
    FakeHost {
        stdin: text.to_vec(),
        file: None,
    }
}

#[test]
fn stdin_ok_is_one_compact_json_line() {
    let r = exec(&[], &stdin(b"flowchart LR\nA-->B\n"));
    assert_eq!(r.code, EXIT_OK);
    assert!(r.stdout.starts_with("{\"schema_version\":1,"));
    assert!(r.stdout.ends_with("}\n"));
    assert_eq!(r.stdout.matches('\n').count(), 1);
    assert_eq!(r.stderr, "");
}

#[test]
fn dash_means_stdin_and_pretty_is_the_same_document() {
    let host = stdin(b"flowchart LR\nA-->B\n");
    let compact = exec(&["-"], &host);
    let pretty = exec(&["--pretty", "-"], &host);
    assert_eq!(pretty.code, EXIT_OK);
    assert!(pretty.stdout.contains("\n  \"bridge\""));
    let strip = |s: &str| s.split_whitespace().collect::<String>();
    assert_eq!(strip(&compact.stdout), strip(&pretty.stdout));
}

#[test]
fn a_named_file_is_read_instead_of_stdin() {
    let host = FakeHost {
        stdin: b"sequenceDiagram\n".to_vec(),
        file: Some(("in.mmd", b"stateDiagram-v2\n[*] --> A\n".to_vec())),
    };
    let r = exec(&["in.mmd"], &host);
    assert_eq!(r.code, EXIT_OK);
    assert!(r.stdout.contains("\"family\":\"state\""));
}

#[test]
fn exit_codes_distinguish_error_and_unsupported() {
    let r = exec(&[], &stdin(b"sequenceDiagram\nA->>B: hi\n"));
    assert_eq!(r.code, EXIT_UNSUPPORTED);
    assert!(r.stdout.contains("\"status\":\"unsupported\""));
    let r = exec(&[], &stdin(b"flowchart TD\nA --> \n"));
    assert_eq!(r.code, EXIT_ERROR);
    assert!(r.stdout.contains("\"code\":\"parse_error\""));
    assert!(r.stdout.contains("\"span\":{\"line\":2,\"column\":7}"));
}

#[test]
fn usage_errors_print_nothing_to_stdout() {
    for args in [&["--bogus"][..], &["a", "b"], &["-", "a"], &["a", "-"]] {
        let r = exec(args, &stdin(b""));
        assert_eq!(r.code, EXIT_USAGE, "{args:?}");
        assert_eq!(r.stdout, "");
        assert!(r.stderr.contains("USAGE"));
    }
}

#[test]
fn help_exits_zero() {
    let r = exec(&["--help"], &stdin(b""));
    assert_eq!(r.code, EXIT_OK);
    assert!(r.stdout.contains("USAGE"));
    assert_eq!(exec(&["-h"], &stdin(b"")).code, EXIT_OK);
}

#[test]
fn unreadable_or_non_utf8_input_is_an_io_failure() {
    let r = exec(&["missing.mmd"], &stdin(b""));
    assert_eq!(r.code, EXIT_IO);
    assert_eq!(r.stdout, "");
    assert!(r.stderr.contains("cannot read input"));
    let r = exec(&[], &stdin(&[0x66, 0xff, 0xfe]));
    assert_eq!(r.code, EXIT_IO);
    assert!(r.stderr.contains("UTF-8"));
}

#[test]
fn oversized_input_is_a_bound_error_not_an_io_failure() {
    // One byte over the 64 KiB default, ending in the middle of a multi-byte
    // character so a naive decode would fail.
    let mut big = b"flowchart TD\n".to_vec();
    big.extend(std::iter::repeat_n(b'x', 65_536 - big.len() - 1));
    big.extend("é".as_bytes()); // 2 bytes: total = 65_537
    big.extend(b"tail that is never read");
    let r = exec(&[], &stdin(&big));
    assert_eq!(r.code, EXIT_ERROR);
    assert!(r.stdout.contains("\"name\":\"max_input_bytes\""));
    assert!(!r.stdout.contains("tail"));
}

struct BrokenStdin;
impl Read for BrokenStdin {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("boom"))
    }
}
struct BrokenHost;
impl Host for BrokenHost {
    fn open(&self, _: &str) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(BrokenStdin))
    }
    fn stdin(&self) -> Box<dyn Read> {
        Box::new(BrokenStdin)
    }
}

struct BrokenPipe;
impl io::Write for BrokenPipe {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn read_and_write_failures_are_reported() {
    let mut err = Vec::new();
    let code = run(&[], &BrokenHost, &mut Vec::new(), &mut err);
    assert_eq!(code, EXIT_IO);
    assert!(String::from_utf8(err).unwrap().contains("boom"));

    let mut err = Vec::new();
    let host = stdin(b"flowchart TD\nA-->B\n");
    let code = run(&[], &host, &mut BrokenPipe, &mut err);
    assert_eq!(code, EXIT_IO);
    assert!(String::from_utf8(err)
        .unwrap()
        .contains("cannot write output"));
}

#[test]
fn identical_runs_are_byte_identical() {
    let host = stdin(b"stateDiagram-v2\n[*] --> A\nstate B {\n  [*] --> C\n}\nA --> B\n");
    let a = exec(&[], &host);
    let b = exec(&[], &host);
    assert_eq!(a.stdout, b.stdout);
    assert_eq!(a.code, EXIT_OK);
}
