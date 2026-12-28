//! # WAV Sink (MUS01 Stage 8)
//!
//! The last stage of the note-to-sound chain:
//!
//! ```text
//! ... -> PCM audio -> WAV bytes -> an injected sink
//! ```
//!
//! This crate root is *pure*: it never opens a file. [`write_wav`] needs a
//! [`WavByteSink`] and [`read_wav`] a [`WavByteSource`]. Each is a single
//! method, so whoever holds one can do exactly that one thing.
//!
//! Programs that want real files build them in [`host`]; tests and other
//! backends implement the traits themselves.
//!
//! ## Security
//!
//! **CWE-400 (resource exhaustion)** - nothing larger than [`MAX_WAV_BYTES`]
//! (64 MiB) is written or decoded, whatever a source returns.
//!
//! **CWE-22 (path traversal)** - handled by the only module with paths,
//! [`host`].

#![forbid(unsafe_code)]

use std::error::Error;
use std::fmt;
use std::io;

use pcm_audio::{PcmAudio, PcmError};

pub mod host;

/// Maximum WAV file size read or written by this crate: 64 MiB (CWE-400).
pub const MAX_WAV_BYTES: usize = pcm_audio::MAX_WAV_BYTES;

/// Errors produced by the WAV sink.
#[derive(Debug, Clone, PartialEq)]
pub enum WavSinkError {
    /// The path failed a CWE-22 validation rule.
    InvalidPath(String),
    /// An I/O operation failed.
    Io {
        operation: &'static str,
        kind: io::ErrorKind,
        message: String,
    },
    /// The WAV data would exceed (or does exceed) [`MAX_WAV_BYTES`].
    OversizedWav { size: usize, max: usize },
    /// The PCM codec rejected the audio or the WAV bytes.
    Pcm(PcmError),
}

impl fmt::Display for WavSinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(reason) => write!(f, "invalid WAV path: {reason}"),
            Self::Io {
                operation, message, ..
            } => write!(f, "I/O error during {operation}: {message}"),
            Self::OversizedWav { size, max } => {
                write!(f, "WAV data of {size} bytes exceeds the {max}-byte limit")
            }
            Self::Pcm(error) => write!(f, "PCM codec error: {error}"),
        }
    }
}

impl Error for WavSinkError {}

impl From<PcmError> for WavSinkError {
    fn from(error: PcmError) -> Self {
        Self::Pcm(error)
    }
}

/// Authority to write one WAV container.
pub trait WavByteSink {
    /// Replace the destination's content with `bytes`.
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), WavSinkError>;
}

/// Authority to read one WAV container.
pub trait WavByteSource {
    /// Return the content, reading at most `limit` bytes.
    fn read_bytes(&mut self, limit: usize) -> Result<Vec<u8>, WavSinkError>;
}

/// Serialize `audio` into canonical RIFF/WAVE bytes (no file access), refusing
/// output larger than [`MAX_WAV_BYTES`].
pub fn to_wav_bytes(audio: &PcmAudio) -> Result<Vec<u8>, WavSinkError> {
    let bytes = audio.to_wav_bytes()?;
    if bytes.len() > MAX_WAV_BYTES {
        return Err(WavSinkError::OversizedWav {
            size: bytes.len(),
            max: MAX_WAV_BYTES,
        });
    }
    Ok(bytes)
}

/// Serialize `audio` into `sink` and return the number of bytes written.
///
/// The audio is encoded and bounds-checked before the sink is touched, so a
/// codec failure never truncates an existing destination.
pub fn write_wav<S: WavByteSink + ?Sized>(
    sink: &mut S,
    audio: &PcmAudio,
) -> Result<usize, WavSinkError> {
    let bytes = to_wav_bytes(audio)?;
    sink.write_bytes(&bytes)?;
    Ok(bytes.len())
}

/// Read one WAV container from `source` and decode it.
///
/// The source is asked for one byte more than [`MAX_WAV_BYTES`] so that an
/// oversized input is told apart from one that exactly fits. Its answer is
/// checked, not trusted. Malformed content yields [`WavSinkError::Pcm`].
pub fn read_wav<S: WavByteSource + ?Sized>(source: &mut S) -> Result<PcmAudio, WavSinkError> {
    from_wav_bytes(&source.read_bytes(MAX_WAV_BYTES + 1)?)
}

/// Decode WAV bytes already in memory (bounded by [`MAX_WAV_BYTES`]).
pub fn from_wav_bytes(bytes: &[u8]) -> Result<PcmAudio, WavSinkError> {
    if bytes.len() > MAX_WAV_BYTES {
        return Err(WavSinkError::OversizedWav {
            size: bytes.len(),
            max: MAX_WAV_BYTES,
        });
    }
    Ok(PcmAudio::from_wav_bytes(bytes)?)
}
