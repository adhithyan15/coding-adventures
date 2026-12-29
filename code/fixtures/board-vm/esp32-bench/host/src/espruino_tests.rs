//! Tests of `espruino` against a fake Espruino console.
//!
//! The fake understands what the real board would see: lines, DLE (no echo),
//! Ctrl-C, the bench's `#X`, and exactly the statements the host generates
//! (print a marker, erase, a `\xNN`-escaped Storage write, reboot, the radio
//! switches). Anything else is an `Uncaught SyntaxError`, as on a board.
//! Faults:
//!
//! | Fault          | Models                                              |
//! |----------------|-----------------------------------------------------|
//! | `deaf_for`     | a board still booting after the port reset          |
//! | `no_prompt`    | a board that is not Espruino, or wedged             |
//! | `echo_only`    | something that echoes input but runs nothing        |
//! | `garbage`      | wrong baud: bytes, never a marker                   |
//! | `endless`      | a board printing forever                            |
//! | `hang_at`      | the interpreter hangs after N writes                |
//! | `reset_at`     | brownout or watchdog after N writes                 |
//! | `raise_at`     | an exception (out of memory) on a write             |
//! | `refuse_write` | Storage full: `write` returns false                 |
//! | `lose_at`      | input lost: a write arrives short and still parses  |
//! | `lossy`        | the same on every write                             |
//! | `flow_control` | XON/XOFF sprinkled into the output                  |
//! | `no_reboot`    | a radio switch that does not restart the board      |
//! | `serving`      | the boot code's serve() holds the console           |
//! | `partial_line` | a half-typed line left at the prompt                |

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use crate::espruino::{
    crc32, disable_radios, put_files, valid_name, write_statement, Upload, BOOT_FILE,
};
use crate::fake::FakeClock;
use crate::link::{ByteLink, Clock};

#[derive(Default, Clone)]
struct Faults {
    deaf_for: Duration,
    no_prompt: bool,
    echo_only: bool,
    garbage: bool,
    endless: bool,
    hang_at: Option<usize>,
    reset_at: Option<usize>,
    raise_at: Option<usize>,
    refuse_write: bool,
    lose_at: Option<usize>,
    lossy: bool,
    flow_control: bool,
    no_reboot: bool,
    serving: bool,
    partial_line: bool,
}

#[derive(Default)]
struct State {
    line: Vec<u8>,
    out: Vec<u8>,
    files: BTreeMap<String, Vec<u8>>,
    /// Names in the order writes to them began.
    written: Vec<String>,
    writes: usize,
    hung: bool,
    serving: bool,
    reboots: u32,
    ble: bool,
    wifi: bool,
    faults: Faults,
    clock: Option<Rc<FakeClock>>,
}

#[derive(Clone, Default)]
struct FakeConsole(Rc<RefCell<State>>);

fn unescape(literal: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut rest = literal;
    while !rest.is_empty() {
        let hex = rest.strip_prefix("\\x")?.get(..2)?;
        out.push(u8::from_str_radix(hex, 16).ok()?);
        rest = &rest[4..];
    }
    Some(out)
}

impl State {
    fn say(&mut self, text: &str) {
        let mut bytes = text.as_bytes().to_vec();
        if self.faults.flow_control {
            bytes = bytes.iter().flat_map(|&b| [0x13, b, 0x11]).collect();
        }
        self.out.extend(bytes);
    }

    fn reboot(&mut self) {
        self.reboots += 1;
        self.line.clear();
        // The boot code, if whole, serves the bench again.
        self.serving = self.files.contains_key(BOOT_FILE);
        self.say("\r\n 2v29\r\nhttp://espruino.com/Donate\r\n\r\n>");
    }

    /// One `write('name',"...",offset,total)`.
    fn storage_write(&mut self, args: &str) -> Result<bool, &'static str> {
        let (name, rest) = args.split_once("',\"").ok_or("SyntaxError")?;
        let (literal, numbers) = rest.split_once("\",").ok_or("SyntaxError")?;
        let (offset, total) = numbers.split_once(',').ok_or("SyntaxError")?;
        let offset: usize = offset.parse().map_err(|_| "SyntaxError")?;
        let total: usize = total.parse().map_err(|_| "SyntaxError")?;
        let mut bytes = unescape(literal).ok_or("SyntaxError")?;
        if self.faults.lossy || Some(self.writes) == self.faults.lose_at {
            // One "\xNN" group went missing: still a valid statement.
            bytes.remove(bytes.len() / 2);
        }
        if self.faults.refuse_write {
            return Ok(false);
        }
        if offset == 0 {
            self.files.insert(name.to_string(), vec![0xFF; total]);
            self.written.push(name.to_string());
        }
        let file = self.files.get_mut(name).ok_or("Error: no file")?;
        let end = offset + bytes.len();
        if file.len() != total || end > total {
            return Ok(false);
        }
        file[offset..end].copy_from_slice(&bytes);
        Ok(true)
    }

    fn run(&mut self, statement: &str) {
        if statement == "E.reboot()" {
            return self.reboot();
        }
        for (call, ble) in [
            ("ESP32.enableBLE(false)", true),
            ("ESP32.enableWifi(false)", false),
        ] {
            if statement == call {
                if ble {
                    self.ble = false;
                } else {
                    self.wifi = false;
                }
                self.files.remove(BOOT_FILE);
                if !self.faults.no_reboot {
                    self.reboot();
                }
                return;
            }
        }
        if let Some(n) = statement
            .strip_prefix("print('~S'+")
            .and_then(|s| s.strip_suffix(')'))
        {
            return self.say(&format!("~S{n}\r\n>"));
        }
        let (erased, print) = match statement
            .strip_prefix("require('Storage').erase('")
            .and_then(|s| s.split_once("');"))
        {
            Some((name, print)) => {
                self.files.remove(name);
                (true, print)
            }
            None => (false, statement),
        };
        let parsed = print
            .strip_prefix("print('~W'+")
            .and_then(|s| s.split_once("+'='+(("))
            .and_then(|(n, s)| Some((n, s.strip_suffix(")?1:0))")?)));
        let Some((n, expr)) = parsed else {
            return self.say("Uncaught SyntaxError: bad statement\r\n>");
        };
        let ok = if erased && expr == "true" {
            true
        } else if let Some((name, want)) = expr
            .strip_prefix("(E.CRC32(require('Storage').read('")
            .and_then(|s| s.split_once("'))>>>0)=="))
        {
            let held = self.files.get(name).map(|b| crc32(b));
            held.is_some() && held == want.parse().ok()
        } else if let Some(args) = expr
            .strip_prefix("require('Storage').write('")
            .and_then(|s| s.strip_suffix(')'))
        {
            self.writes += 1;
            if Some(self.writes) == self.faults.raise_at {
                return self.say("Uncaught Error: Out of memory\r\n>");
            }
            if Some(self.writes) == self.faults.hang_at {
                self.hung = true;
                return;
            }
            if Some(self.writes) == self.faults.reset_at {
                return self.reboot();
            }
            match self.storage_write(args) {
                Ok(ok) => ok,
                Err(e) => return self.say(&format!("Uncaught {e}\r\n>")),
            }
        } else {
            return self.say("Uncaught SyntaxError: bad statement\r\n>");
        };
        self.say(&format!("~W{n}={}\r\n>", u8::from(ok)));
    }
}

impl ByteLink for FakeConsole {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut s = self.0.borrow_mut();
        if s.faults.endless {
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
        if now < s.faults.deaf_for || s.faults.no_prompt || s.hung {
            return Ok(());
        }
        if s.faults.garbage {
            s.out
                .extend_from_slice(&[0xF8, 0x00, 0x7F, b'~', b'S', 0xFF]);
            return Ok(());
        }
        if s.faults.echo_only {
            s.out.extend_from_slice(bytes);
            return Ok(());
        }
        for &b in bytes {
            match b {
                // Ctrl-C clears the line; serve() sees it as a plain byte.
                0x03 if !s.serving => s.line.clear(),
                0 if s.serving => s.line.clear(),
                0 => {}
                b'\n' => {
                    let line = std::mem::take(&mut s.line);
                    let line = String::from_utf8_lossy(&line).into_owned();
                    if s.serving {
                        if line == "#X" {
                            s.serving = false;
                            s.say("#BVMEXIT\n\0>");
                        }
                    } else if let Some(statement) = line.strip_prefix('\x10') {
                        s.run(statement);
                    } else if !line.is_empty() {
                        s.say(&format!("{line}\r\nUncaught SyntaxError\r\n>"));
                    }
                }
                _ => s.line.push(b),
            }
        }
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn setup(faults: Faults) -> (FakeConsole, Rc<FakeClock>) {
    let console = FakeConsole::default();
    let clock = Rc::new(FakeClock::default());
    {
        let mut s = console.0.borrow_mut();
        s.serving = faults.serving;
        if faults.partial_line {
            s.line = b"var x = (".to_vec();
        }
        (s.ble, s.wifi) = (true, true);
        s.faults = faults;
        s.clock = Some(clock.clone());
    }
    (console, clock)
}

const TIMEOUT: Duration = Duration::from_secs(3);
const FILES: [(&str, &[u8]); 2] = [(".bootcde", b"serve()\n"), ("mix.js", b"var x;\n")];

fn put(console: &FakeConsole, clock: &FakeClock) -> io::Result<Upload> {
    let mut link = console.clone();
    put_files(&mut link, clock, &FILES, TIMEOUT)
}

fn assert_uploaded(console: &FakeConsole) {
    let s = console.0.borrow();
    for (name, bytes) in FILES {
        assert_eq!(s.files[name], bytes, "{name}");
    }
    assert!(s.serving, "rebooted into the boot code");
}

#[test]
fn files_arrive_byte_for_byte_boot_code_last_and_the_board_reboots() {
    let (console, clock) = setup(Faults::default());
    // Every byte value, over many chunks.
    let big: Vec<u8> = (0..1300u32).map(|i| (i * 7 % 256) as u8).collect();
    let quotes = b"var q = \"\\\"'\\x41\";\n".to_vec();
    let mut link = console.clone();
    put_files(
        &mut link,
        &*clock,
        &[(BOOT_FILE, &quotes), ("mix.js", &big)],
        TIMEOUT,
    )
    .unwrap();
    let s = console.0.borrow();
    assert_eq!(s.files["mix.js"], big);
    assert_eq!(s.files[BOOT_FILE], quotes);
    assert_eq!(s.written, ["mix.js", BOOT_FILE], "boot code written last");
    assert_eq!(s.reboots, 1);
}

#[test]
fn a_board_still_booting_serving_or_mid_line_is_reached() {
    for faults in [
        Faults {
            deaf_for: Duration::from_millis(1500),
            ..Faults::default()
        },
        Faults {
            serving: true,
            ..Faults::default()
        },
        Faults {
            serving: true,
            deaf_for: Duration::from_millis(1500),
            ..Faults::default()
        },
        Faults {
            partial_line: true,
            ..Faults::default()
        },
        Faults {
            flow_control: true,
            ..Faults::default()
        },
    ] {
        let (console, clock) = setup(faults);
        put(&console, &clock).unwrap();
        assert_uploaded(&console);
    }
}

#[test]
fn a_board_that_shows_no_marker_times_out_once() {
    for faults in [
        Faults {
            no_prompt: true,
            ..Faults::default()
        },
        // Negative control: the echoed source must not pass for its output.
        Faults {
            echo_only: true,
            ..Faults::default()
        },
        Faults {
            garbage: true,
            ..Faults::default()
        },
    ] {
        let (console, clock) = setup(faults);
        let err = put(&console, &clock).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        assert!(clock.now() < TIMEOUT + Duration::from_secs(1));
        assert!(console.0.borrow().files.is_empty());
    }
}

#[test]
fn a_board_that_never_stops_printing_is_cut_off() {
    let (console, clock) = setup(Faults {
        endless: true,
        ..Faults::default()
    });
    let err = put(&console, &clock).unwrap_err();
    assert!(err.to_string().contains("too much"), "{err}");
}

/// A fault that strikes once mid-upload: the second attempt succeeds, and
/// the caller learns there were two, and whether the board restarted.
#[test]
fn a_passing_fault_mid_upload_is_retried() {
    for (faults, restarts) in [
        (
            Faults {
                reset_at: Some(2),
                ..Faults::default()
            },
            1,
        ),
        (
            Faults {
                raise_at: Some(2),
                ..Faults::default()
            },
            0,
        ),
        // Silent loss: every statement succeeds; only the checksum knows.
        (
            Faults {
                lose_at: Some(1),
                ..Faults::default()
            },
            0,
        ),
    ] {
        let (console, clock) = setup(faults);
        let want = Upload {
            attempts: 2,
            restarts,
        };
        assert_eq!(put(&console, &clock).unwrap(), want);
        assert_uploaded(&console);
    }
}

/// A fault that stays: the upload fails saying why, in bounded time, leaves
/// no boot code to serve a half-written workload, and works once it clears.
#[test]
fn a_lasting_fault_fails_and_a_later_upload_recovers() {
    let cases = [
        (
            Faults {
                hang_at: Some(2),
                ..Faults::default()
            },
            "did not send",
        ),
        (
            Faults {
                refuse_write: true,
                ..Faults::default()
            },
            "refused",
        ),
        (
            Faults {
                lossy: true,
                ..Faults::default()
            },
            "read back wrong",
        ),
    ];
    for (faults, why) in cases {
        let lossy = faults.lossy;
        let (console, clock) = setup(faults);
        // A boot code from an earlier upload is there to begin with.
        console
            .0
            .borrow_mut()
            .files
            .insert(BOOT_FILE.into(), b"old".to_vec());
        let err = put(&console, &clock).unwrap_err();
        assert!(err.to_string().contains(why), "{why}: {err}");
        assert!(clock.now() < Duration::from_secs(20), "{why}");
        {
            let mut s = console.0.borrow_mut();
            assert_eq!(s.reboots, 0, "{why}: nothing is started");
            // A link that loses data can leave a wrong boot code behind;
            // nothing runs it, since the upload never reboots into it.
            assert!(
                lossy || !s.files.contains_key(BOOT_FILE),
                "{why}: stale boot code"
            );
            // The fault clears (power cycle, space freed).
            s.faults = Faults::default();
            s.hung = false;
            s.line.clear();
        }
        let want = Upload {
            attempts: 1,
            restarts: 0,
        };
        assert_eq!(put(&console, &clock).unwrap(), want);
        assert_uploaded(&console);
    }
}

#[test]
fn crc32_is_the_standard_one() {
    assert_eq!(crc32(b""), 0);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn a_bad_name_or_size_is_refused_before_anything_is_sent() {
    let long = "n".repeat(29);
    let huge = vec![b'x'; 40_000];
    let bad: [(&str, &[u8]); 7] = [
        ("", b"x"),
        (".hidden", b"x"),
        ("a/b.js", b"x"),
        ("x'y.js", b"x"),
        (&long, b"x"),
        ("empty.js", b""),
        ("huge.js", &huge),
    ];
    for (name, bytes) in bad {
        let (console, clock) = setup(Faults::default());
        let mut link = console.clone();
        assert!(
            put_files(&mut link, &*clock, &[(name, bytes)], TIMEOUT).is_err(),
            "{name}"
        );
        assert!(console.0.borrow().out.is_empty());
    }
    assert!(valid_name(BOOT_FILE) && valid_name("mix.js"));
}

#[test]
fn file_bytes_cannot_escape_the_literal() {
    let hostile = b"\",0,1);E.reboot();(\"";
    let src = write_statement("a.js", hostile, 0, hostile.len());
    let literal = src
        .strip_prefix("require('Storage').write('a.js',\"")
        .and_then(|s| s.strip_suffix(&format!("\",0,{})", hostile.len())))
        .unwrap();
    assert_eq!(unescape(literal).unwrap(), hostile);
}

/// Negative control for the fake: it must reject what a board would.
#[test]
fn the_fake_refuses_a_statement_the_host_does_not_generate() {
    let (mut console, _clock) = setup(Faults::default());
    console.write_all(b"\x10require('fs')\n").unwrap();
    assert!(console.0.borrow().out.starts_with(b"Uncaught "));
}

#[test]
fn radios_are_switched_off_with_a_restart_each() {
    let (console, clock) = setup(Faults {
        serving: true,
        ..Faults::default()
    });
    let mut link = console.clone();
    disable_radios(&mut link, &*clock, TIMEOUT).unwrap();
    let s = console.0.borrow();
    assert!(!s.ble && !s.wifi);
    assert_eq!(s.reboots, 2);
}

#[test]
fn a_radio_switch_that_does_not_restart_the_board_fails() {
    let (console, clock) = setup(Faults {
        no_reboot: true,
        ..Faults::default()
    });
    let mut link = console.clone();
    let err = disable_radios(&mut link, &*clock, TIMEOUT).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(clock.now() < Duration::from_secs(10));
}
