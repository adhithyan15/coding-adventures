//! # emu-host-stdio: real-terminal adapters for the VOS console (VOS-006a)
//!
//! The composer side of the boundary. [`emu_host_console`] defines the
//! [`ByteSource`](emu_host_console::ByteSource) and
//! [`ByteSink`](emu_host_console::ByteSink) interfaces and proves the pump
//! against fakes; this crate instantiates those interfaces over the
//! process's real standard streams. The verified core never sees these
//! types: only the host binary (the composer) wires them into
//! [`pump`](emu_host_console::pump).
//!
//! ## Two layers
//!
//! The trait implementations are zero-state [`Copy`] adapters over the
//! process globals: [`StdinSource`] (a unit struct — the input state
//! lives in the OS, not in the adapter) and [`StdoutSink`] (just the
//! sticky failure latch). [`Copy`] is what the interfaces demand, and it
//! is also the honest shape: grabbing `io::stdin()` performs no I/O, so
//! there is nothing worth threading by value.
//!
//! The generic [`FdSource`]/[`FdSink`] pair offers the same call shapes
//! over any owned [`Read`]/[`Write`] — cursors, vectors, files, and
//! failing writers in tests; file-backed consoles for a composer. They
//! deliberately do *not* implement the traits (an owned reader is not
//! [`Copy`]); the shared logic is small enough to read side by side.
//!
//! ## Error contract
//!
//! A source read error (or EOF) is end-of-input: `None`, and the pump
//! simply stops feeding. A sink write or flush error latches the sticky
//! failure flag; later pushes are skipped, the pump keeps draining the
//! device (so no FIFO grows without bound), and the host checks the latch
//! after the session. Nothing panics on I/O errors.
//!
//! ## Flushing
//!
//! Every push is flushed, so a guest prompt is visible before the next
//! blocking read. For a human-speed console the cost is irrelevant; for
//! a pipe the flush is a no-op syscall the OS absorbs.
//!
//! Class **H** (host/composer, VOS01 section 1.6): this crate owns OS
//! authority by design, so the component shape rules do not bind it. The
//! `stdio` capability is declared in `required_capabilities.json`.

#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_host_console::{ByteSink, ByteSource};
use std::io::{Read, Write};

/// Read one byte. A short read cannot happen against a one-byte buffer;
/// `Ok(0)` is EOF and `Err` is a resource failure — both are
/// end-of-input, never a panic. Shared by the generic and production
/// sources so the logic is proven once, against injected readers.
fn read_one_byte<R: Read>(mut reader: R) -> Option<u8> {
    let mut buf = [0u8; 1];
    match reader.read(&mut buf) {
        Ok(1) => Some(buf[0]),
        _ => None,
    }
}

/// Write one byte and flush so a guest prompt is visible before the next
/// blocking read. Shared by the generic and production sinks; `false`
/// latches the caller's failure flag.
fn write_one_byte<W: Write>(writer: &mut W, b: u8) -> bool {
    writer.write_all(&[b]).is_ok() && writer.flush().is_ok()
}

/// A byte source over any owned reader: cursors and failing readers in
/// tests, files for a composer. `None` means the resource has nothing
/// more to give — EOF or a read error, which the caller treats
/// identically. Constructing this performs no I/O.
pub struct FdSource<R> {
    reader: R,
}

impl<R> FdSource<R> {
    /// Wrap a reader as a byte source. No I/O happens here.
    pub fn new(reader: R) -> FdSource<R> {
        FdSource { reader }
    }
}

impl<R: Read> FdSource<R> {
    /// Read one byte; see [`read_one_byte`] for the contract.
    pub fn next_byte(self) -> (Option<u8>, Self) {
        let FdSource { mut reader } = self;
        let byte = read_one_byte(&mut reader);
        (byte, FdSource { reader })
    }
}

/// The production input: stdin as a [`ByteSource`]. A unit struct — the
/// input state lives in the OS, so there is nothing to thread — which
/// is also what makes it [`Copy`]. Grabbing the handle performs no I/O.
#[derive(Clone, Copy, Debug)]
pub struct StdinSource;

/// Build the production input source. No I/O happens here.
pub fn stdin_source() -> StdinSource {
    StdinSource
}

impl ByteSource for StdinSource {
    /// Read one byte from stdin. Same contract as
    /// [`FdSource::next_byte`]: `Ok(0)` (EOF, e.g. piped input runs
    /// out) and `Err` both end the feed. This path needs a terminal or
    /// a redirected stdin, so tests cover construction only; the logic
    /// is proven against injected readers on [`FdSource`].
    fn next_byte(self) -> (Option<u8>, Self) {
        // One line names the global; the logic is [`read_one_byte`],
        // proven against injected readers. This line needs a terminal
        // or redirected stdin, so tests cover construction only.
        (read_one_byte(std::io::stdin()), self)
    }
}

/// A byte sink over any owned writer, with a sticky failure latch.
/// [`FdSink::failed`] latches on the first failed write or flush and
/// never clears; later pushes are skipped.
pub struct FdSink<W> {
    writer: W,
    failed: bool,
}

impl<W> FdSink<W> {
    /// Wrap a writer as a byte sink. No I/O happens here.
    pub fn new(writer: W) -> FdSink<W> {
        FdSink {
            writer,
            failed: false,
        }
    }

    /// Whether any push has failed so far. Once latched, it never
    /// clears: the host checks it after the session.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Reclaim the writer (for tests to read back what landed, or for a
    /// composer sequencing two sessions over one stream). By value, like
    /// everything else here.
    pub fn into_writer(self) -> W {
        self.writer
    }
}

impl<W: Write> FdSink<W> {
    /// Write one byte and flush; see [`write_one_byte`]. A latched sink
    /// skips the write; a fresh failure latches and the sink still
    /// threads through.
    pub fn push_byte(mut self, b: u8) -> Self {
        if !self.failed && !write_one_byte(&mut self.writer, b) {
            self.failed = true;
        }
        self
    }
}

/// The production output: stdout as a [`ByteSink`]. Just the sticky
/// failure latch — the stream state lives in the OS — which is what
/// makes it [`Copy`].
#[derive(Clone, Copy, Debug)]
pub struct StdoutSink {
    failed: bool,
}

/// Build the production output sink. No I/O happens here.
pub fn stdout_sink() -> StdoutSink {
    StdoutSink { failed: false }
}

impl StdoutSink {
    /// Whether any push has failed so far. Once latched, it never
    /// clears: the host checks it after the session.
    pub fn failed(self) -> bool {
        self.failed
    }
}

impl ByteSink for StdoutSink {
    /// Write one byte to stdout and flush so prompts are visible before
    /// the next blocking read. Same latch contract as
    /// [`FdSink::push_byte`].
    fn push_byte(self, b: u8) -> Self {
        if self.failed {
            return self;
        }
        // One statement names the global; the logic is
        // [`write_one_byte`]. Only the success path runs in tests (the
        // harness captures the byte); failing a real stdout takes a pty.
        let mut out = std::io::stdout();
        StdoutSink {
            failed: !write_one_byte(&mut out, b),
        }
    }
}
