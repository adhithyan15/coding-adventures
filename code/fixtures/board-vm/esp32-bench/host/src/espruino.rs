//! Espruino's REPL, just enough to put files on a board and restart it
//! (BVM21: choosing the workload, and the edit in iteration latency). The
//! JavaScript twin of `rawrepl.rs`.
//!
//! Espruino has no machine protocol like MicroPython's raw REPL: the host
//! types JavaScript at the prompt. The pieces that make that reliable:
//!
//! | Host sends                  | Why                                          |
//! |-----------------------------|----------------------------------------------|
//! | `\x00#X\n`                  | ends the bench's `serve()`, if it is running |
//! | Ctrl-C                      | clears a half-typed line, stops running code |
//! | `\x10` before a line        | Espruino runs that line without echoing it   |
//! | `print('~S'+7)`             | a marker the echoed source can never contain |
//!
//! Every statement ends by printing a marker built by concatenation, so the
//! reply `~W7=1` can only come from the statement having run: an echo of
//! the source holds `'~W'+7+'='`, not `~W7=`.
//!
//! Files go to Espruino's Storage with `require('Storage').write`, a chunk at
//! a time. The boot code, `.bootcde`, is erased before anything is written
//! and written last, so an upload cut short leaves no boot code that serves
//! an earlier or a half-written workload. `E.reboot()` then runs it.
//!
//! Input can be lost on the way in: Espruino 2v29 fills its input buffer from
//! another thread with no lock (`jshInterruptOff` is empty). On Linux that
//! is a real race, seen by ThreadSanitizer, and it can corrupt input or crash
//! the interpreter. It is the likely cause of an "Invalid escape sequence"
//! seen once on that build. On the ESP32 both tasks are pinned to core 0 and
//! the one that fills the buffer has the higher priority (targets/esp32/
//! main.c), so the other cannot interrupt a fill part-way. Input can still be
//! lost there (a board restarting), and a whole `\xNN` group lost that way
//! would still parse, so after writing, the
//! board's CRC-32 of each file is compared with the host's, and an upload
//! that fails is started again, at most `ATTEMPTS` times. The caller is told
//! how many attempts it took, and how many of them the board's restart
//! ended, so a run can record both.
//!
//! As in `rawrepl`, no byte of a file is ever source: file bytes travel as
//! `\xNN` escapes inside a string literal, and names are limited to
//! `[A-Za-z0-9_.]`. Each exchange is bounded in size and in time. An
//! `Uncaught` error, a refused write, or the board's boot banner (it
//! restarted) fails the upload.

use std::io;
use std::time::Duration;

use crate::link::{ByteLink, Clock};

const CTRL_C: u8 = 0x03;
/// DLE: run the line that follows without echoing it.
const DLE: u8 = 0x10;
/// Flow control Espruino may put anywhere in its output.
const XON: u8 = 0x11;
const XOFF: u8 = 0x13;

/// The boot code Espruino runs on every start.
pub const BOOT_FILE: &str = ".bootcde";
/// Printed by Espruino as it starts.
pub const BANNER: &[u8] = b"espruino.com";
/// How long to wait for the marker before interrupting again.
const RETRY: Duration = Duration::from_millis(500);
/// The pause after "#X" and after Ctrl-C, so each is handled on its own.
const SETTLE: Duration = Duration::from_millis(60);
/// File bytes per statement; 4x that in escaped source, well inside the
/// board's 4 KiB input buffer.
const CHUNK: usize = 128;
/// The most a board may send while we wait for one reply.
const MAX_REPLY: usize = 64 * 1024;
/// The most a file may hold.
const MAX_FILE: usize = 32 * 1024;
/// How many times an upload or a setting is tried.
const ATTEMPTS: u32 = 3;

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// A Storage file name the generated source can quote without escaping:
/// 1 to 28 (Espruino's limit) of `[A-Za-z0-9_.]`, not starting with a dot
/// unless it is the boot code.
pub fn valid_name(name: &str) -> bool {
    name == BOOT_FILE
        || (!name.is_empty()
            && name.len() <= 28
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.'))
}

fn contains(got: &[u8], pattern: &[u8]) -> bool {
    got.windows(pattern.len()).any(|w| w == pattern)
}

/// Read until `done` holds for everything read so far (flow-control bytes
/// removed), within `deadline`. Returns everything read.
fn read_until(
    link: &mut dyn ByteLink,
    clock: &dyn Clock,
    deadline: Duration,
    what: &str,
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
                format!("board did not send {what}"),
            ));
        }
        match link.read(&mut buf) {
            Ok(0) => clock.sleep(Duration::from_millis(1)),
            Ok(n) => got.extend(buf[..n].iter().filter(|&&b| b != XON && b != XOFF)),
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

fn send_statement(link: &mut dyn ByteLink, statement: &str) -> io::Result<()> {
    let mut line = vec![DLE];
    line.extend_from_slice(statement.as_bytes());
    line.push(b'\n');
    link.write_all(&line)?;
    link.flush()
}

/// An open REPL and the number of the next marker.
struct Repl<'a> {
    link: &'a mut dyn ByteLink,
    clock: &'a dyn Clock,
    timeout: Duration,
    next: u32,
    /// Statements answered by the boot banner: the board restarted.
    restarts: u32,
}

impl Repl<'_> {
    /// Leave serve(), interrupt anything else, and wait until a statement
    /// runs. Opening the port can reset the board, a booting board drops
    /// what it is sent and then starts serve() again, so all of it repeats
    /// until the marker arrives.
    fn sync(&mut self) -> io::Result<()> {
        let deadline = self.clock.now() + self.timeout;
        loop {
            self.link.write_all(b"\x00#X\n")?;
            self.link.flush()?;
            self.clock.sleep(SETTLE);
            self.link.write_all(&[CTRL_C])?;
            self.link.flush()?;
            self.clock.sleep(SETTLE);
            self.next += 1;
            let n = self.next;
            send_statement(self.link, &format!("print('~S'+{n})"))?;
            let marker = format!("~S{n}\r\n");
            let wait = (self.clock.now() + RETRY).min(deadline);
            match read_until(self.link, self.clock, wait, "the prompt's marker", |got| {
                contains(got, marker.as_bytes())
            }) {
                Ok(_) => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::TimedOut && self.clock.now() < deadline => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Run `body` (statements ending in the expression `ok`, which must be
    /// true) and check the reply.
    fn exec(&mut self, body: &str, ok: &str) -> io::Result<()> {
        self.next += 1;
        let n = self.next;
        send_statement(
            self.link,
            &format!("{body}print('~W'+{n}+'='+(({ok})?1:0))"),
        )?;
        let marker = format!("~W{n}=");
        let complete = |got: &[u8]| {
            got.windows(marker.len() + 1)
                .any(|w| w.starts_with(marker.as_bytes()))
        };
        let deadline = self.clock.now() + self.timeout;
        let reply = read_until(
            self.link,
            self.clock,
            deadline,
            "a statement's marker",
            |got| complete(got) || contains(got, BANNER) || contains(got, b"Uncaught "),
        )?;
        if contains(&reply, BANNER) {
            self.restarts += 1;
            return Err(invalid("the board restarted during the upload"));
        }
        if !complete(&reply) {
            // Read the rest of the error line for the message.
            let mut rest = reply;
            let soon = self.clock.now() + Duration::from_millis(100);
            if let Ok(more) =
                read_until(self.link, self.clock, soon, "", |got| got.contains(&b'\n'))
            {
                rest.extend_from_slice(&more);
            }
            let text = String::from_utf8_lossy(&rest);
            let from = text.find("Uncaught ").unwrap_or(0);
            let error: String = text[from..].trim().chars().take(200).collect();
            return Err(invalid(&format!("board raised: {error}")));
        }
        let at = reply
            .windows(marker.len())
            .position(|w| w == marker.as_bytes())
            .expect("checked by complete");
        if reply[at + marker.len()] != b'1' {
            return Err(invalid("the board refused the write (Storage full?)"));
        }
        Ok(())
    }
}

/// The statement that writes `chunk` at `offset` of a `total`-byte file.
pub fn write_statement(name: &str, chunk: &[u8], offset: usize, total: usize) -> String {
    let mut src = format!("require('Storage').write('{name}',\"");
    for b in chunk {
        src.push_str(&format!("\\x{b:02x}"));
    }
    src.push_str(&format!("\",{offset},{total})"));
    src
}

/// The CRC-32 (IEEE, reflected) that Espruino's `E.CRC32` computes.
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |c, _| {
            (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

/// Whether another attempt can help: the board answered wrongly or not at
/// all. A port that failed stays failed.
fn retriable(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::TimedOut
    )
}

/// One pass over the files, in order.
fn upload(repl: &mut Repl<'_>, files: &[(&str, &[u8])]) -> io::Result<()> {
    repl.exec(&format!("require('Storage').erase('{BOOT_FILE}');"), "true")?;
    for (name, bytes) in files {
        if *name != BOOT_FILE {
            repl.exec(&format!("require('Storage').erase('{name}');"), "true")?;
        }
        for (i, chunk) in bytes.chunks(CHUNK).enumerate() {
            let write = write_statement(name, chunk, i * CHUNK, bytes.len());
            repl.exec("", &write)?;
        }
    }
    for (name, bytes) in files {
        let check = format!(
            "(E.CRC32(require('Storage').read('{name}'))>>>0)=={}",
            crc32(bytes)
        );
        repl.exec("", &check).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("{name} read back wrong or not at all: {e}"),
            )
        })?;
    }
    Ok(())
}

/// What an upload that succeeded cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Upload {
    /// Passes over the files, the one that succeeded included.
    pub attempts: u32,
    /// Passes ended by the board printing its boot banner.
    pub restarts: u32,
}

/// Stop the bench, write each `(name, bytes)` file (the boot code last,
/// whatever its place in `files`), check what the board holds and reboot so
/// the boot code runs.
pub fn put_files(
    link: &mut dyn ByteLink,
    clock: &dyn Clock,
    files: &[(&str, &[u8])],
    timeout: Duration,
) -> io::Result<Upload> {
    for (name, bytes) in files {
        if !valid_name(name) {
            return Err(invalid(&format!("file name {name:?} is not [A-Za-z0-9_.]")));
        }
        if bytes.is_empty() || bytes.len() > MAX_FILE {
            return Err(invalid(&format!(
                "{name}: Storage holds files of 1 to {MAX_FILE} bytes here"
            )));
        }
    }
    let mut ordered = files.to_vec();
    ordered.sort_by_key(|(name, _)| *name == BOOT_FILE);
    let mut repl = Repl {
        link,
        clock,
        timeout,
        next: 0,
        restarts: 0,
    };
    let mut attempt = 1;
    loop {
        repl.sync()?;
        match upload(&mut repl, &ordered) {
            Ok(()) => break,
            Err(e) if retriable(&e) && attempt < ATTEMPTS => attempt += 1,
            Err(e) => return Err(e),
        }
    }
    send_statement(repl.link, "E.reboot()")?;
    Ok(Upload {
        attempts: attempt,
        restarts: repl.restarts,
    })
}

/// Send one radio switch and wait for the restart it causes.
fn switch_off(repl: &mut Repl<'_>, call: &str) -> io::Result<()> {
    send_statement(repl.link, call)?;
    let deadline = repl.clock.now() + repl.timeout;
    let reply = read_until(repl.link, repl.clock, deadline, "its boot banner", |got| {
        contains(got, BANNER) || contains(got, b"Uncaught ")
    })?;
    if !contains(&reply, BANNER) {
        return Err(invalid(&format!("the board refused {call}")));
    }
    Ok(())
}

/// Switch Bluetooth and Wi-Fi off, as no other contender has a radio running.
/// Each setting is stored on the board; Espruino then removes saved code and
/// restarts itself, which this waits for. The boot chunk of every run
/// reports both, so whether it took is checked there.
pub fn disable_radios(
    link: &mut dyn ByteLink,
    clock: &dyn Clock,
    timeout: Duration,
) -> io::Result<()> {
    let mut repl = Repl {
        link,
        clock,
        timeout,
        next: 0,
        restarts: 0,
    };
    for call in ["ESP32.enableBLE(false)", "ESP32.enableWifi(false)"] {
        let mut attempt = 1;
        loop {
            repl.sync()?;
            match switch_off(&mut repl, call) {
                Ok(()) => break,
                Err(e) if retriable(&e) && attempt < ATTEMPTS => attempt += 1,
                Err(e) => return Err(e),
            }
        }
    }
    repl.sync()
}
