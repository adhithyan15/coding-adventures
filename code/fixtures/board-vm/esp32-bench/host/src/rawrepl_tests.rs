//! Tests of `rawrepl` against a fake MicroPython raw REPL.
//!
//! The fake understands exactly the protocol and the generated source the
//! real board would see: Ctrl-A enters the raw REPL, source ending in
//! Ctrl-D is "run" by a tiny interpreter of the three statements
//! `write_source` generates (open, write a `\xNN`-escaped bytes literal,
//! close), and Ctrl-B, Ctrl-D leave and soft-reset. Anything else in the
//! source is a SyntaxError on stderr, as on a board. Faults:
//!
//! | Fault            | Models                                     |
//! |------------------|--------------------------------------------|
//! | `no_raw_repl`    | not MicroPython, or a hung interpreter     |
//! | `raise_on_write` | full filesystem, read-only filesystem      |
//! | `no_ok`          | a raw REPL that drops the source           |
//! | `endless_output` | a board printing forever                   |
//! | `deaf_for`       | a board still booting after the port reset |
//! | `serving`        | main.py's serve() holds the console        |
//!
//! `machine.bootloader()` makes the fake answer "OK" and then go silent, as
//! a board does when it reboots into its ROM loader.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use crate::fake::FakeClock;
use crate::link::{ByteLink, Clock};
use crate::rawrepl::{
    enter_bootloader, put_files, valid_name, write_source, BOOTLOADER_SOURCE, PROMPT, RAW_BANNER,
};

#[derive(Default, Clone)]
struct Faults {
    no_raw_repl: bool,
    raise_on_write: bool,
    no_ok: bool,
    endless_output: bool,
    /// Bytes written before this much fake time has passed are dropped.
    deaf_for: Duration,
    /// Starts inside serve(): only "#X\n" (after 0x00) gives the prompt.
    serving: bool,
}

#[derive(Default)]
struct State {
    raw: bool,
    source: Vec<u8>,
    out: Vec<u8>,
    files: BTreeMap<String, Vec<u8>>,
    open: Option<String>,
    soft_resets: u32,
    /// The source of the run that rebooted the board into its loader.
    bootloader: Option<String>,
    serving: bool,
    line: Vec<u8>,
    faults: Faults,
    clock: Option<Rc<FakeClock>>,
}

#[derive(Clone, Default)]
struct FakeRepl(Rc<RefCell<State>>);

/// Parse `b'\x41\x42'` (only `\xNN` escapes, as write_source emits).
fn parse_escaped(literal: &str) -> Option<Vec<u8>> {
    let body = literal.strip_prefix("b'")?.strip_suffix("')")?;
    let mut out = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        let hex = rest.strip_prefix("\\x")?;
        out.push(u8::from_str_radix(hex.get(..2)?, 16).ok()?);
        rest = &hex[2..];
    }
    Some(out)
}

impl State {
    fn run(&mut self) -> Result<(), String> {
        let source = String::from_utf8(std::mem::take(&mut self.source)).map_err(|_| "utf8")?;
        for line in source.lines() {
            if line == "import machine" {
                continue;
            }
            if line == "machine.bootloader()" {
                self.bootloader = Some(source.clone());
                return Ok(());
            }
            if let Some(rest) = line.strip_prefix("f=open('") {
                let (name, mode) = rest.split_once("','").ok_or("SyntaxError")?;
                let mode = mode.strip_suffix("')").ok_or("SyntaxError")?;
                if mode == "wb" {
                    self.files.insert(name.to_string(), Vec::new());
                } else if mode != "ab" {
                    return Err("ValueError".into());
                }
                self.open = Some(name.to_string());
            } else if let Some(literal) = line.strip_prefix("f.write(") {
                if self.faults.raise_on_write {
                    return Err("OSError: [Errno 28] ENOSPC".into());
                }
                let bytes = parse_escaped(literal).ok_or("SyntaxError")?;
                let name = self.open.clone().ok_or("NameError")?;
                self.files.entry(name).or_default().extend(bytes);
            } else if line == "f.close()" {
                self.open = None;
            } else {
                return Err(format!("SyntaxError: {line}"));
            }
        }
        Ok(())
    }
}

impl ByteLink for FakeRepl {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut s = self.0.borrow_mut();
        if s.faults.endless_output && s.raw {
            buf.fill(b'.');
            return Ok(buf.len());
        }
        let n = s.out.len().min(buf.len());
        buf[..n].copy_from_slice(&s.out[..n]);
        s.out.drain(..n);
        Ok(n)
    }
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut s = self.0.borrow_mut();
        let now = s.clock.as_ref().map_or(Duration::ZERO, |c| c.now());
        // Rebooted into the loader: what was queued before ("OK") can still
        // be read, but nothing sent now reaches an interpreter.
        if now < s.faults.deaf_for || s.bootloader.is_some() {
            return Ok(());
        }
        for &b in bytes {
            if s.serving {
                // The bench core: Ctrl-C is an ordinary byte here.
                match b {
                    0 => s.line.clear(),
                    b'\n' => {
                        if s.line == b"#X" {
                            s.serving = false;
                            s.out.extend_from_slice(b"#BVMEXIT\n\0MicroPython\r\n>>> ");
                        }
                        s.line.clear();
                    }
                    _ => s.line.push(b),
                }
                continue;
            }
            match (s.raw, b) {
                (false, 0x01) if !s.faults.no_raw_repl => {
                    s.raw = true;
                    s.out.extend_from_slice(RAW_BANNER);
                }
                (false, 0x04) => s.soft_resets += 1,
                (false, 0x03) => s.out.extend_from_slice(PROMPT),
                (false, _) => {}
                (true, 0x02) => s.raw = false,
                (true, 0x04) => {
                    if s.faults.no_ok {
                        s.source.clear();
                        continue;
                    }
                    s.out.extend_from_slice(b"OK");
                    let result = s.run();
                    if s.bootloader.is_some() {
                        continue;
                    }
                    let err = result.err().unwrap_or_default();
                    s.out.extend_from_slice(b"\x04");
                    s.out.extend_from_slice(err.as_bytes());
                    s.out.extend_from_slice(b"\x04>");
                }
                (true, _) => s.source.push(b),
            }
        }
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn setup(faults: Faults) -> (FakeRepl, Rc<FakeClock>) {
    let repl = FakeRepl::default();
    let clock = Rc::new(FakeClock::default());
    repl.0.borrow_mut().serving = faults.serving;
    repl.0.borrow_mut().faults = faults;
    repl.0.borrow_mut().clock = Some(clock.clone());
    (repl, clock)
}

const TIMEOUT: Duration = Duration::from_secs(2);

#[test]
fn files_arrive_byte_for_byte_and_the_board_soft_resets() {
    let (repl, clock) = setup(Faults::default());
    let mut link = repl.clone();
    // Every byte value, and more than one chunk, and an empty file.
    let big: Vec<u8> = (0..1300u32).map(|i| (i * 7 % 256) as u8).collect();
    let quotes = b"x = '\\'; print(\"\\x41\")\n".to_vec();
    put_files(
        &mut link,
        &*clock,
        &[("mix.py", &big), ("main.py", &quotes), ("empty.py", b"")],
        TIMEOUT,
    )
    .unwrap();
    let s = repl.0.borrow();
    assert_eq!(s.files["mix.py"], big);
    assert_eq!(s.files["main.py"], quotes);
    assert_eq!(s.files["empty.py"], b"");
    assert!(!s.raw, "left the raw REPL");
    assert_eq!(s.soft_resets, 1);
}

#[test]
fn a_board_still_booting_is_interrupted_until_it_listens() {
    let (repl, clock) = setup(Faults {
        deaf_for: Duration::from_millis(1200),
        ..Faults::default()
    });
    let mut link = repl.clone();
    put_files(&mut link, &*clock, &[("a.py", b"x")], TIMEOUT).unwrap();
    assert_eq!(repl.0.borrow().files["a.py"], b"x");
    assert!(clock.now() >= Duration::from_millis(1200));
}

#[test]
fn a_board_serving_the_bench_is_released_with_x() {
    let (repl, clock) = setup(Faults {
        serving: true,
        ..Faults::default()
    });
    let mut link = repl.clone();
    put_files(&mut link, &*clock, &[("a.py", b"x")], TIMEOUT).unwrap();
    assert_eq!(repl.0.borrow().files["a.py"], b"x");
}

#[test]
fn a_board_reset_by_the_open_and_serving_again_is_still_reached() {
    // The #X sent while it boots is lost; a later one must get through.
    let (repl, clock) = setup(Faults {
        serving: true,
        deaf_for: Duration::from_millis(1500),
        ..Faults::default()
    });
    let mut link = repl.clone();
    put_files(&mut link, &*clock, &[("a.py", b"x")], TIMEOUT).unwrap();
    assert_eq!(repl.0.borrow().files["a.py"], b"x");
}

#[test]
fn a_board_that_never_listens_times_out_once() {
    let (repl, clock) = setup(Faults {
        deaf_for: Duration::from_secs(3600),
        ..Faults::default()
    });
    let mut link = repl.clone();
    let err = put_files(&mut link, &*clock, &[("a.py", b"x")], TIMEOUT).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(clock.now() < TIMEOUT + Duration::from_secs(1));
}

#[test]
fn a_bad_file_name_is_refused_before_anything_is_sent() {
    for name in ["", ".hidden", "a/b.py", "x'y.py", "a b", &"n".repeat(33)] {
        let (repl, clock) = setup(Faults::default());
        let mut link = repl.clone();
        assert!(
            put_files(&mut link, &*clock, &[(name, b"x")], TIMEOUT).is_err(),
            "{name}"
        );
        assert!(repl.0.borrow().out.is_empty() && !repl.0.borrow().raw);
    }
    assert!(valid_name("main.py") && valid_name("mix_viper.py"));
}

#[test]
fn a_board_without_a_raw_repl_times_out() {
    let (repl, clock) = setup(Faults {
        no_raw_repl: true,
        ..Faults::default()
    });
    let mut link = repl.clone();
    let err = put_files(&mut link, &*clock, &[("a.py", b"x")], TIMEOUT).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(clock.now() < Duration::from_secs(5));
}

#[test]
fn an_exception_on_the_board_fails_the_upload_with_its_text() {
    let (repl, clock) = setup(Faults {
        raise_on_write: true,
        ..Faults::default()
    });
    let mut link = repl.clone();
    let err = put_files(&mut link, &*clock, &[("a.py", b"x")], TIMEOUT).unwrap_err();
    assert!(err.to_string().contains("ENOSPC"), "{err}");
    assert_eq!(
        repl.0.borrow().soft_resets,
        0,
        "no restart after a failed upload"
    );
}

#[test]
fn a_raw_repl_that_never_says_ok_times_out() {
    let (repl, clock) = setup(Faults {
        no_ok: true,
        ..Faults::default()
    });
    let mut link = repl.clone();
    let err = put_files(&mut link, &*clock, &[("a.py", b"x")], TIMEOUT).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
}

#[test]
fn a_board_that_never_stops_printing_is_cut_off() {
    let (repl, clock) = setup(Faults {
        endless_output: true,
        ..Faults::default()
    });
    let mut link = repl.clone();
    assert!(put_files(&mut link, &*clock, &[("a.py", b"x")], TIMEOUT).is_err());
}

#[test]
fn file_bytes_cannot_escape_the_literal() {
    // Whatever the file holds, the source is the three generated
    // statements, and the literal is only \xNN escapes.
    let hostile = b"')\nimport os\nos.remove('main.py')\nf.write(b'";
    let src = write_source("a.py", hostile, true);
    let lines: Vec<&str> = src.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[1]
        .trim_start_matches("f.write(b'")
        .trim_end_matches("')")
        .split("\\x")
        .skip(1)
        .all(|h| h.len() == 2 && h.chars().all(|c| c.is_ascii_hexdigit())));
}

#[test]
fn bootloader_sends_only_its_fixed_source_and_needs_ok() {
    let (repl, clock) = setup(Faults {
        serving: true,
        ..Faults::default()
    });
    let mut link = repl.clone();
    enter_bootloader(&mut link, &*clock, TIMEOUT).unwrap();
    let s = repl.0.borrow();
    assert_eq!(s.bootloader.as_deref(), Some(BOOTLOADER_SOURCE));
    assert!(s.files.is_empty(), "no file is left on the board");
    assert_eq!(s.soft_resets, 0);
}

#[test]
fn bootloader_fails_when_the_source_is_not_accepted() {
    for faults in [
        Faults {
            no_ok: true,
            ..Faults::default()
        },
        Faults {
            no_raw_repl: true,
            ..Faults::default()
        },
        Faults {
            deaf_for: Duration::from_secs(3600),
            ..Faults::default()
        },
    ] {
        let (repl, clock) = setup(faults);
        let mut link = repl.clone();
        let err = enter_bootloader(&mut link, &*clock, TIMEOUT).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(repl.0.borrow().bootloader.is_none());
    }
}
