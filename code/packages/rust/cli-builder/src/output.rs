// output.rs -- Writing help and version text without panicking
// ============================================================
//
// `print!` panics when the write fails. The most ordinary way for that to
// happen is a pipe whose reader has already gone:
//
//   $ tool --help | head -n 1
//                    ^ exits after one line; our next write gets EPIPE
//
// Rust ignores the SIGPIPE signal by default, so the failure arrives as an
// `io::Error`, and `print!` turns it into a panic message and exit code 101.
//
// The library still does not touch standard output itself. The program passes
// in the writer (usually `&mut std::io::stdout()`), which also lets a test
// pass a writer that fails on purpose.

use std::io::{ErrorKind, Write};

/// Exit status when the text was written, or the reader stopped listening.
///
/// A closed pipe is not a failure of ours: the reader took what it wanted.
pub const OUTPUT_OK: u8 = 0;

/// Exit status when writing failed for any other reason (a full disk, say).
pub const OUTPUT_FAILED: u8 = 1;

/// Write `text` to `out`, flush it, and return the process exit status.
///
/// Nothing is added to `text`; include the trailing newline yourself.
///
/// | what happened          | returns           |
/// |------------------------|-------------------|
/// | written and flushed    | [`OUTPUT_OK`]     |
/// | reader closed the pipe | [`OUTPUT_OK`]     |
/// | any other I/O error    | [`OUTPUT_FAILED`] |
///
/// ```
/// let mut out = Vec::new();
/// let status = cli_builder::write_output(&mut out, "1.0.0\n");
/// assert_eq!(status, 0);
/// assert_eq!(out, b"1.0.0\n");
/// ```
pub fn write_output<W: Write + ?Sized>(out: &mut W, text: &str) -> u8 {
    // Flushing matters: standard output is buffered, and an error left in the
    // buffer at exit would be silently lost.
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => OUTPUT_OK,
        Err(e) if e.kind() == ErrorKind::BrokenPipe => OUTPUT_OK,
        Err(_) => OUTPUT_FAILED,
    }
}
