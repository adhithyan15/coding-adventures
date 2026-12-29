//! MicroPython's raw REPL, just enough to put files on a board and restart
//! it (BVM21: choosing the workload, and the edit in iteration latency).
//!
//! The raw REPL is the machine interface MicroPython offers beside its
//! interactive prompt (`pyboard.py` and `mpremote` use it):
//!
//! | Host sends            | Board answers                                   |
//! |-----------------------|-------------------------------------------------|
//! | Ctrl-C, Ctrl-C        | stops whatever runs; back at the `>>>` prompt   |
//! | Ctrl-A                | `raw REPL; CTRL-B to exit\r\n>`                 |
//! | source text, Ctrl-D   | `OK`, then stdout, `\x04`, stderr, `\x04`, `>`  |
//! | Ctrl-B                | leaves the raw REPL                             |
//! | Ctrl-D at the prompt  | soft reset: `main.py` runs again                |
//!
//! `enter_bootloader` sends one fixed source instead, `machine.bootloader()`,
//! which reboots the board into its ROM loader (the RP2040's BOOTSEL) so a
//! new image can be flashed. It leaves no file behind, unlike a `main.py`
//! that would send the board back to the loader on every boot.
//!
//! Before any of that the host sends `#X`, which ends the bench's `serve()`
//! and returns the console to the REPL. At the REPL `#X` is only a comment.
//!
//! The source this module sends is generated, never taken from a file: a
//! file's bytes travel as `\xNN` escapes inside a bytes literal, so nothing
//! in a workload file can break out of the literal and run as code here.
//! File names are limited to `[A-Za-z0-9_.]` for the same reason. Each
//! exchange is bounded in size (a few KiB of source) and in time, and any
//! text on the board's stderr fails the upload.

use std::io;
use std::time::Duration;

use crate::link::{ByteLink, Clock};

const CTRL_A: u8 = 0x01;
const CTRL_B: u8 = 0x02;
const CTRL_C: u8 = 0x03;
const CTRL_D: u8 = 0x04;

pub const RAW_BANNER: &[u8] = b"raw REPL; CTRL-B to exit\r\n>";
/// The interactive prompt.
pub const PROMPT: &[u8] = b">>> ";
/// How long to wait for the prompt before interrupting again.
const RETRY: Duration = Duration::from_millis(250);
/// File bytes per exchange; 4x that in escaped source.
const CHUNK: usize = 512;
/// The most a board may send while we wait for one reply.
const MAX_REPLY: usize = 64 * 1024;

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// A file name the board will accept and the generated source can quote
/// without escaping: 1 to 32 of `[A-Za-z0-9_.]`, not starting with a dot.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

/// Read until `pattern` has arrived, within `deadline` (a time on `clock`).
/// Returns everything read, pattern included.
fn read_until(
    link: &mut dyn ByteLink,
    clock: &dyn Clock,
    pattern: &[u8],
    deadline: Duration,
) -> io::Result<Vec<u8>> {
    read_until_with(link, clock, deadline, |got| {
        got.windows(pattern.len()).any(|w| w == pattern)
    })
    .map_err(|e| match e.kind() {
        io::ErrorKind::TimedOut => io::Error::new(
            io::ErrorKind::TimedOut,
            format!("board did not send {:?}", String::from_utf8_lossy(pattern)),
        ),
        _ => e,
    })
}

/// Read until `done` holds for everything read so far, within `deadline`.
/// Returns everything read.
fn read_until_with(
    link: &mut dyn ByteLink,
    clock: &dyn Clock,
    deadline: Duration,
    done: impl Fn(&[u8]) -> bool,
) -> io::Result<Vec<u8>> {
    let mut got = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        if done(&got) {
            return Ok(got);
        }
        if got.len() > MAX_REPLY {
            return Err(invalid("board sent too much while we waited"));
        }
        if clock.now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "board did not finish its reply",
            ));
        }
        match link.read(&mut buf) {
            Ok(0) => clock.sleep(Duration::from_millis(1)),
            Ok(n) => got.extend_from_slice(&buf[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                ) =>
            {
                clock.sleep(Duration::from_millis(1))
            }
            Err(e) => return Err(e),
        }
    }
}

/// The Python source that writes `bytes` to `name`, truncating it first
/// when `first` is set.
pub fn write_source(name: &str, bytes: &[u8], first: bool) -> String {
    let mut src = format!(
        "f=open('{name}','{}')\nf.write(b'",
        if first { "wb" } else { "ab" }
    );
    for b in bytes {
        src.push_str(&format!("\\x{b:02x}"));
    }
    src.push_str("')\nf.close()\n");
    src
}

/// Run `source` in the raw REPL; fail on any stderr output.
fn exec(
    link: &mut dyn ByteLink,
    clock: &dyn Clock,
    source: &str,
    timeout: Duration,
) -> io::Result<()> {
    link.write_all(source.as_bytes())?;
    link.write_all(&[CTRL_D])?;
    link.flush()?;
    // A whole reply is "OK", stdout, \x04, stderr, \x04, ">". Read until the
    // ">" after the second \x04 that follows "OK"; only then parse it.
    let reply = read_until_with(link, clock, clock.now() + timeout, |got| {
        reply_parts(got).is_some()
    })?;
    let (before, _stdout, stderr) = reply_parts(&reply).expect("checked by read_until_with");
    if before.iter().any(|b| !b.is_ascii_whitespace()) {
        // Something answered before "OK": not a raw REPL listening to us.
        return Err(invalid("raw REPL did not accept the source"));
    }
    if !stderr.is_empty() {
        return Err(invalid(&format!(
            "board raised: {}",
            String::from_utf8_lossy(stderr).trim()
        )));
    }
    Ok(())
}

/// Split a complete raw REPL reply into (bytes before "OK", stdout,
/// stderr), or None while it is incomplete.
fn reply_parts(got: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let ok = got.windows(2).position(|w| w == b"OK")?;
    let after = &got[ok + 2..];
    let first = after.iter().position(|&b| b == CTRL_D)?;
    let second = first + 1 + after[first + 1..].iter().position(|&b| b == CTRL_D)?;
    if after.get(second + 1) != Some(&b'>') {
        return None;
    }
    Some((&got[..ok], &after[..first], &after[first + 1..second]))
}

/// Leave serve(), interrupt anything else, and enter the raw REPL.
fn enter_raw(link: &mut dyn ByteLink, clock: &dyn Clock, timeout: Duration) -> io::Result<()> {
    // Opening the port can reset the board (on the ESP32 DevKit, DTR/RTS
    // drive EN), and a board still booting drops what it is sent, then
    // starts serve() again from main.py, where Ctrl-C is off. So both the
    // #X and the interrupt repeat until ">>> " arrives. At the prompt, "#X"
    // is only a comment.
    let deadline = clock.now() + timeout;
    loop {
        link.write_all(b"\x00#X\n")?;
        link.write_all(&[b'\r', CTRL_C, CTRL_C])?;
        link.flush()?;
        match read_until(link, clock, PROMPT, (clock.now() + RETRY).min(deadline)) {
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::TimedOut && clock.now() < deadline => {}
            Err(e) => return Err(e),
        }
    }
    link.write_all(&[CTRL_A])?;
    link.flush()?;
    read_until(link, clock, RAW_BANNER, clock.now() + timeout)?;
    Ok(())
}

/// Stop the bench, write each `(name, bytes)` file, and soft-reset the board
/// so its `main.py` starts again.
pub fn put_files(
    link: &mut dyn ByteLink,
    clock: &dyn Clock,
    files: &[(&str, &[u8])],
    timeout: Duration,
) -> io::Result<()> {
    for (name, _) in files {
        if !valid_name(name) {
            return Err(invalid(&format!("file name {name:?} is not [A-Za-z0-9_.]")));
        }
    }
    enter_raw(link, clock, timeout)?;
    for (name, bytes) in files {
        let mut first = true;
        for chunk in bytes.chunks(CHUNK) {
            exec(link, clock, &write_source(name, chunk, first), timeout)?;
            first = false;
        }
        if bytes.is_empty() {
            exec(link, clock, &write_source(name, &[], true), timeout)?;
        }
    }
    // Leave the raw REPL and soft-reset: main.py runs serve() again.
    link.write_all(&[CTRL_B, CTRL_D])?;
    link.flush()
}

/// The source `enter_bootloader` runs; nothing else is ever sent with it.
pub const BOOTLOADER_SOURCE: &str = "import machine\nmachine.bootloader()\n";

/// Stop the bench and reboot the board into its ROM loader. Success means
/// the raw REPL accepted the source (it answered "OK" and nothing but
/// whitespace before it); the board then resets without answering further,
/// so whether it reached the loader is for the caller to check (on the
/// RP2040, `picotool info`).
pub fn enter_bootloader(
    link: &mut dyn ByteLink,
    clock: &dyn Clock,
    timeout: Duration,
) -> io::Result<()> {
    enter_raw(link, clock, timeout)?;
    link.write_all(BOOTLOADER_SOURCE.as_bytes())?;
    link.write_all(&[CTRL_D])?;
    link.flush()?;
    let reply = read_until(link, clock, b"OK", clock.now() + timeout)?;
    let ok = reply
        .windows(2)
        .position(|w| w == b"OK")
        .expect("checked by read_until");
    if reply[..ok].iter().any(|b| !b.is_ascii_whitespace()) {
        return Err(invalid("raw REPL did not accept the source"));
    }
    Ok(())
}
