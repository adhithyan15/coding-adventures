//! # audio-device-sink
//!
//! Composition and test-double crate for backend-neutral PCM playback.
//!
//! All contract types (`AudioSink`, `PcmFormat`, `PcmPlaybackBuffer`,
//! `PlaybackReport`, `AudioSinkError`, guards) live in
//! `audio-device-sink-contract` and are re-exported here. This crate adds the
//! `NoopAudioSink` test/teaching double and the Warrant evidence harness that
//! binds `audio-device-sink.warrant` to the contract entry points.
//!
//! ## Security & Safety Hardening (VER15)
//!
//! - **Memory safety**: `#![forbid(unsafe_code)]` guarantees zero `unsafe` blocks.
//! - **CWE-20 (Improper Input Validation)**: Strict bounds on sample rate,
//!   channel count, bit depth, durations, and finite floating-point parameters.
//! - **CWE-190 (Integer Overflow / Wraparound)**: All sample, frame, and byte
//!   counts use checked `u64`/`usize` arithmetic instead of floating-point casts
//!   or unchecked multiplication.
//! - **CWE-400 (Uncontrolled Resource Consumption)**: Pre-flight resource caps
//!   reject oversized requests before allocation, and error messages are O(1)
//!   bounded.
//!
//! See `audio-device-sink-contract` for the per-item bound documentation.

#![forbid(unsafe_code)]

pub mod capabilities;

pub use audio_device_sink_contract::*;

/// Test and teaching sink that accepts buffers without touching a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoopAudioSink {
    backend_name: &'static str,
}

impl NoopAudioSink {
    /// Construct a no-op sink with a visible backend name.
    pub const fn new(backend_name: &'static str) -> Self {
        Self { backend_name }
    }
}

impl AudioSink for NoopAudioSink {
    fn play_blocking(&self, buffer: &PcmPlaybackBuffer) -> Result<PlaybackReport, AudioSinkError> {
        PcmPlaybackBuffer::validate_sample_count(buffer.sample_count(), buffer.format())?;
        Ok(PlaybackReport::for_buffer(buffer, self.backend_name))
    }
}
