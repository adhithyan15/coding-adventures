//! The VM's **host byte capabilities** — the two narrow traits a host injects
//! so a program can read and write bytes (LANG83 amendment A3, LANG108
//! DE11–DE13).
//!
//! ```text
//!   application boundary            vm-core                  IIR program
//!   ────────────────────            ───────                  ───────────
//!   impl ByteInput  ───inject──▶  VMCore::set_byte_input  ◀── host_read_byte
//!   impl ByteOutput ───inject──▶  VMCore::set_byte_output ◀── host_write_byte
//! ```
//!
//! Reading and writing are **separate capabilities**: a host can grant one
//! without the other, and never passes them as a bundle. A `VMCore` starts
//! with neither. A program that uses an op the host did not grant ends with
//! [`HostError::Denied`]; nothing in this crate falls back to the process's
//! own stdin or stdout.
//!
//! (The LANG83 output *builtins* — `print_i64`, `putchar`, … — predate these
//! traits and still write to the process's stdout; they are being retired.)

/// A source of program input bytes (Spec 13 `stdin:read`).
pub trait ByteInput: Send + Sync {
    /// The next byte, unchanged (no decoding, no newline translation), or
    /// `None` at end of input. Blocks until one of the two is known.
    ///
    /// After the first `None` the VM stops calling this, so end of input is
    /// sticky whatever the source does.
    fn read_byte(&mut self) -> Result<Option<u8>, HostError>;
}

/// A sink for program output bytes (Spec 13 `stdout:write`).
pub trait ByteOutput: Send + Sync {
    /// Append one byte. The sink may buffer it until [`ByteOutput::flush`].
    fn write_byte(&mut self, byte: u8) -> Result<(), HostError>;

    /// Deliver every byte written so far. The VM calls this before a read
    /// that could block and when the run ends, however it ends.
    fn flush(&mut self) -> Result<(), HostError>;
}

/// Why a host call failed. End of input is a value, not a failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    /// The input stream reported an error other than end of input.
    ReadFailed(String),
    /// A write or flush failed: closed pipe, full disk, short write.
    WriteFailed(String),
    /// The host was not granted the capability the call needs.
    Denied,
}

impl HostError {
    /// The stable code name (`ReadFailed`, `WriteFailed`, `Denied`).
    pub fn code(&self) -> &'static str {
        match self {
            HostError::ReadFailed(_) => "ReadFailed",
            HostError::WriteFailed(_) => "WriteFailed",
            HostError::Denied => "Denied",
        }
    }
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostError::ReadFailed(why) | HostError::WriteFailed(why) => {
                write!(f, "host: {}: {why}", self.code())
            }
            HostError::Denied => write!(f, "host: {}", self.code()),
        }
    }
}

impl std::error::Error for HostError {}

/// The capabilities a `VMCore` was given, plus the per-run stream state.
#[derive(Default)]
pub struct HostIo {
    input: Option<Box<dyn ByteInput>>,
    output: Option<Box<dyn ByteOutput>>,
    /// End of input was seen in this run: every later read reports it.
    at_end: bool,
    /// A write or flush failed in this run: no further write or flush.
    output_failed: bool,
}

impl HostIo {
    pub(crate) fn set_input(&mut self, input: Box<dyn ByteInput>) {
        self.input = Some(input);
    }

    pub(crate) fn set_output(&mut self, output: Box<dyn ByteOutput>) {
        self.output = Some(output);
    }

    /// Forget the previous run's end-of-input and write failure.
    pub(crate) fn start_run(&mut self) {
        self.at_end = false;
        self.output_failed = false;
    }

    /// The next input byte, or `None` at (sticky) end of input. Pending
    /// output is flushed first, so a prompt is visible before the read blocks.
    ///
    /// # Errors
    ///
    /// [`HostError::Denied`] with no input granted, else whatever the flush or
    /// the read reports.
    pub fn read_byte(&mut self) -> Result<Option<u8>, HostError> {
        if self.input.is_none() {
            return Err(HostError::Denied);
        }
        self.flush()?;
        if self.at_end {
            return Ok(None);
        }
        let input = self.input.as_mut().ok_or(HostError::Denied)?;
        let byte = input.read_byte()?;
        self.at_end = byte.is_none();
        Ok(byte)
    }

    /// Append one byte to the granted output.
    ///
    /// # Errors
    ///
    /// [`HostError::Denied`] with no output granted, else the sink's error.
    pub fn write_byte(&mut self, byte: u8) -> Result<(), HostError> {
        let output = self.output.as_mut().ok_or(HostError::Denied)?;
        output.write_byte(byte).inspect_err(|_| self.output_failed = true)
    }

    /// Flush the output sink, unless there is none or it already failed.
    pub(crate) fn flush(&mut self) -> Result<(), HostError> {
        match self.output.as_mut() {
            Some(output) if !self.output_failed => {
                output.flush().inspect_err(|_| self.output_failed = true)
            }
            _ => Ok(()),
        }
    }
}
