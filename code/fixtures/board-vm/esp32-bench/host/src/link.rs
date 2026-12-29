//! # The serial link, behind narrow interfaces
//!
//! Nothing here knows which board is on the other end. The caller injects:
//!
//! * [`SerialPorts`] — open a port with given line settings, and find one by
//!   USB identity (the OS implementation is in `os.rs`, a scripted fake board
//!   with fault injection in `fake.rs`);
//! * [`Clock`] — the time source every timeout and wait uses, so tests run
//!   minutes of simulated waiting in microseconds;
//! * [`LineSettings`] — baud and DTR/RTS levels, plain data chosen at the
//!   command line.
//!
//! On top of a [`ByteLink`] sits [`Link`], which splits the stream into
//! 0x00-terminated chunks: COBS protocol frames, and text chunks starting
//! with "#BVM". Text that arrives while the client waits for a frame is
//! queued, not lost.

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_protocol::{decode_wire_frame, encode_wire_frame};

pub type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

/// A chunk longer than this without a delimiter is garbage, not a slow board.
pub const MAX_CHUNK: usize = 1 << 20;

/// Text chunks that may wait, unread, while the host waits for a protocol
/// frame. A board sends at most one trace per RUN, so more than this is a
/// board that will not stop talking, not one the host is slow to read.
pub const MAX_QUEUED_TEXT: usize = 64;

pub trait Clock {
    /// Time since an arbitrary fixed origin.
    fn now(&self) -> Duration;
    fn sleep(&self, duration: Duration);
}

/// One open serial connection.
pub trait ByteLink {
    /// Read what has arrived. `Ok(0)` or a `TimedOut`/`WouldBlock` error
    /// both mean "nothing yet".
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Write what the link will take now and say how much that was. BVM27's
    /// W0 measurement needs the count when a device stops reading; a link
    /// that cannot report partial writes accepts everything or fails.
    fn write_some(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_all(bytes).map(|()| bytes.len())
    }
    fn flush(&mut self) -> io::Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSettings {
    pub baud: u32,
    pub dtr: bool,
    pub rts: bool,
}

pub trait SerialPorts {
    fn open(&self, path: &str, settings: LineSettings) -> io::Result<Box<dyn ByteLink>>;
    /// The path of a present serial port with this USB identity.
    fn find_usb(&self, vid: u16, pid: u16) -> Option<String>;
}

/// A device path, or `usb:<vid>:<pid>` resolved against the ports present,
/// waiting up to `wait` for it to appear.
pub fn resolve(
    ports: &dyn SerialPorts,
    clock: &dyn Clock,
    spec: &str,
    wait: Duration,
) -> Fallible<String> {
    let Some(ids) = spec.strip_prefix("usb:") else {
        return Ok(spec.to_string());
    };
    let (vid, pid) = ids.split_once(':').ok_or("expected usb:<vid>:<pid>")?;
    let (vid, pid) = (u16::from_str_radix(vid, 16)?, u16::from_str_radix(pid, 16)?);
    let deadline = clock.now() + wait;
    loop {
        if let Some(path) = ports.find_usb(vid, pid) {
            return Ok(path);
        }
        if clock.now() >= deadline {
            return Err(format!("no serial port {spec}").into());
        }
        clock.sleep(Duration::from_millis(200));
    }
}

/// A command as it goes on the wire: resynchronisation byte, then the line.
pub fn command_bytes(line: &str) -> Vec<u8> {
    let mut out = vec![0u8];
    out.extend_from_slice(line.as_bytes());
    out
}

pub fn is_text(chunk: &[u8]) -> bool {
    chunk.starts_with(b"#BVM")
}

/// 32-bit FNV-1a, as `out_end_chunk` in core/bench_core.c computes it.
pub fn fnv1a(bytes: &[u8]) -> u32 {
    bytes.iter().fold(2_166_136_261u32, |h, &b| {
        (h ^ b as u32).wrapping_mul(16_777_619)
    })
}

/// Append the "#SUM" trailer a board puts on every text chunk (the fake
/// board seals with it; the real one does it in C).
#[cfg(test)]
pub fn seal(body: &[u8]) -> Vec<u8> {
    let mut out = body.to_vec();
    out.extend_from_slice(format!("#SUM {}\n", fnv1a(body)).as_bytes());
    out
}

/// True when a text chunk ends with a "#SUM" line matching everything before
/// it. Anything else (no trailer, a bad number, a wrong sum) is not intact.
pub fn chunk_intact(chunk: &[u8]) -> bool {
    let Some(body) = chunk.strip_suffix(b"\n") else {
        return false;
    };
    let start = body.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let Some(digits) = body[start..].strip_prefix(b"#SUM ") else {
        return false;
    };
    let Ok(sum) = std::str::from_utf8(digits).unwrap_or("").parse::<u32>() else {
        return false;
    };
    // The sum covers the chunk up to the start of its own line.
    fnv1a(&chunk[..start]) == sum
}

pub struct Link<'c> {
    io: Box<dyn ByteLink>,
    clock: &'c dyn Clock,
    rx: Vec<u8>,
    text: VecDeque<Vec<u8>>,
    pub timeout: Duration,
}

impl<'c> Link<'c> {
    pub fn new(io: Box<dyn ByteLink>, clock: &'c dyn Clock) -> Self {
        Self {
            io,
            clock,
            rx: Vec::new(),
            text: VecDeque::new(),
            timeout: Duration::from_secs(30),
        }
    }

    /// Send a command line, preceded by 0x00: that byte ends any partial
    /// frame or command the board holds from an earlier failed write, so
    /// the command always starts at a boundary.
    pub fn send_line(&mut self, line: &str) -> io::Result<()> {
        self.io.write_all(&command_bytes(line))?;
        self.io.flush()
    }

    /// The underlying link's [`ByteLink::write_some`].
    pub fn write_some(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.io.write_some(bytes)
    }

    /// The next 0x00-terminated chunk, without its terminator.
    pub fn next_chunk(&mut self) -> io::Result<Vec<u8>> {
        let deadline = self.clock.now() + self.timeout;
        let mut buf = [0u8; 4096];
        loop {
            if let Some(end) = self.rx.iter().position(|&b| b == 0) {
                let chunk = self.rx[..end].to_vec();
                self.rx.drain(..=end);
                return Ok(chunk);
            }
            if self.rx.len() > MAX_CHUNK {
                self.rx.clear();
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "more than 1 MiB without a chunk delimiter",
                ));
            }
            if self.clock.now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "no chunk from board",
                ));
            }
            match self.io.read(&mut buf) {
                Ok(0) => self.clock.sleep(Duration::from_millis(1)),
                Ok(n) => self.rx.extend_from_slice(&buf[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    self.clock.sleep(Duration::from_millis(1))
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The next text chunk, whether queued while waiting for a frame or
    /// arriving now. Frames here are unexpected and skipped.
    ///
    /// Bounded by one timeout overall, not per chunk: a board streaming
    /// chunks that are not text (empty ones, a stuck line of zeros) would
    /// otherwise satisfy every per-chunk timeout and never return.
    pub fn next_text(&mut self) -> io::Result<Vec<u8>> {
        if let Some(chunk) = self.text.pop_front() {
            return Ok(chunk);
        }
        let deadline = self.clock.now() + self.timeout;
        loop {
            if self.clock.now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "no text chunk from board",
                ));
            }
            let chunk = self.next_chunk()?;
            if is_text(&chunk) {
                return Ok(chunk);
            }
        }
    }

    /// Discard everything (ROM boot messages included) up to an intact
    /// boot chunk. The boot chunk carries the CPU clock that every timing is
    /// converted with, so a damaged one is skipped like noise, never used:
    /// one wrong digit in `cpu_hz` would rescale a whole run. The caller asks
    /// again (`reset_and_sync` repeats "#I").
    ///
    /// `deadline` is on the link's clock. The per-chunk timeout alone cannot
    /// end the wait: a board that keeps sending other text never lets it
    /// expire, so the deadline is checked before every chunk.
    pub fn wait_boot(&mut self, deadline: Duration) -> io::Result<Vec<u8>> {
        loop {
            if self.clock.now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "no intact #BVMBOOT chunk before the deadline",
                ));
            }
            let chunk = self.next_text()?;
            if chunk.starts_with(b"#BVMBOOT") && chunk_intact(&chunk) {
                return Ok(chunk);
            }
        }
    }
}

/// Software-reset the board ("#R"), reconnect, and ask for its boot chunk
/// ("#I") until it answers. The same on every board: a USB CDC board's port
/// disappears during the reset and comes back; a bridged board's does not.
pub fn reset_and_sync<'c>(
    ports: &dyn SerialPorts,
    clock: &'c dyn Clock,
    spec: &str,
    settings: LineSettings,
) -> Fallible<(Link<'c>, Vec<u8>)> {
    {
        let path = resolve(ports, clock, spec, Duration::from_secs(15))?;
        let mut io = ports.open(&path, settings)?;
        io.write_all(&command_bytes("#R\n"))?;
        // A USB CDC board can reset before the flush returns, and its port
        // goes away with it; that is the reset working, not a failure.
        let _ = io.flush();
    }
    clock.sleep(Duration::from_millis(1500));
    let deadline = clock.now() + Duration::from_secs(20);
    loop {
        let path = resolve(ports, clock, spec, Duration::ZERO);
        if let Some(io) = path.ok().and_then(|p| ports.open(&p, settings).ok()) {
            let mut link = Link::new(io, clock);
            link.timeout = Duration::from_millis(700);
            for _ in 0..10 {
                if link.send_line("#I\n").is_err() {
                    break;
                }
                match link.wait_boot(deadline) {
                    Ok(boot) => {
                        link.timeout = Duration::from_secs(30);
                        return Ok((link, boot));
                    }
                    Err(e) if e.kind() == io::ErrorKind::TimedOut => continue,
                    Err(_) => break,
                }
            }
        }
        if clock.now() >= deadline {
            return Err("board did not answer #I within 20 s of reset".into());
        }
        clock.sleep(Duration::from_millis(300));
    }
}

/// BVM21: ask a running board for its boot chunk ("#I") without resetting
/// it. A board's facts then describe the run that just ended: on the Uno R4,
/// the deepest stack use since it booted, which a reset would repaint. Asks
/// up to 10 times, 700 ms apart, within 10 s; text that is not an intact
/// boot chunk (a late trace, noise) is skipped, as `wait_boot` does.
pub fn ask_boot(
    ports: &dyn SerialPorts,
    clock: &dyn Clock,
    spec: &str,
    settings: LineSettings,
) -> Fallible<Vec<u8>> {
    let path = resolve(ports, clock, spec, Duration::from_secs(5))?;
    let mut link = Link::new(ports.open(&path, settings)?, clock);
    link.timeout = Duration::from_millis(700);
    let deadline = clock.now() + Duration::from_secs(10);
    for _ in 0..10 {
        link.send_line("#I\n")?;
        match link.wait_boot(deadline) {
            Ok(boot) => return Ok(boot),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err("board did not answer #I within 10 s".into())
}

impl RawFrameTransport for Link<'_> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        // COBS adds one byte per 254, plus the code byte and the delimiter.
        let mut wire = vec![0u8; request.len() + request.len() / 254 + 2];
        let n = encode_wire_frame(request, &mut wire).map_err(|_| TransportError::Io)?;
        self.io
            .write_all(&wire[..n])
            .map_err(|_| TransportError::Io)?;
        self.io.flush().map_err(|_| TransportError::Io)?;
        // One timeout for the whole exchange, as in `next_text`: empty
        // chunks would otherwise keep it waiting forever.
        let deadline = self.clock.now() + self.timeout;
        loop {
            if self.clock.now() >= deadline {
                return Err(TransportError::Io);
            }
            let mut chunk = self.next_chunk().map_err(|_| TransportError::Io)?;
            if is_text(&chunk) {
                // A restart means no response is coming: fail now rather
                // than at the timeout, and leave the chunk for the caller.
                let restarted = chunk.starts_with(b"#BVMRESET");
                if self.text.len() >= MAX_QUEUED_TEXT {
                    return Err(TransportError::Io);
                }
                self.text.push_back(chunk);
                if restarted {
                    return Err(TransportError::Io);
                }
                continue;
            }
            if chunk.is_empty() {
                continue;
            }
            chunk.push(0);
            return decode_wire_frame(&chunk, response_out).map_err(|_| TransportError::Io);
        }
    }
}
