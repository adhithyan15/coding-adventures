//! Score loading and WAV export over injected capabilities (MUS01 / MUS04 / Stage 8).
//!
//! Nothing here opens a file. A score comes from a [`ScoreSource`]; a rendered
//! WAV goes to a [`wav_sink::WavByteSink`]. Programs obtain the file-backed
//! ones from [`crate::host`] and [`wav_sink::host`].

use wav_sink::{write_wav, WavByteSink};

use crate::error::MusicMachineError;
use crate::limits::*;
use crate::portable_parser::parse_portable_score;
use crate::render::{render_portable_score_to_pcm, render_score_to_pcm};
use crate::score_parser::parse_score;
use crate::types::*;

/// Authority to read one score.
pub trait ScoreSource {
    /// Return the content, reading at most `limit` bytes.
    fn read_bytes(&mut self, limit: usize) -> Result<Vec<u8>, MusicMachineError>;
}

/// Read at most [`MAX_SCORE_BYTES`] of UTF-8 from `source` (CWE-400 / CWE-20).
///
/// Asking for one byte more tells an oversized score apart from one that
/// exactly fits.
fn read_score_text<S: ScoreSource + ?Sized>(source: &mut S) -> Result<String, MusicMachineError> {
    let bytes = source.read_bytes(MAX_SCORE_BYTES + 1)?;
    if bytes.len() > MAX_SCORE_BYTES {
        return Err(MusicMachineError::BudgetExceeded(format!(
            "score exceeds MAX_SCORE_BYTES={MAX_SCORE_BYTES}"
        )));
    }
    String::from_utf8(bytes).map_err(|e| MusicMachineError::Io(e.to_string()))
}

/// Read and parse a beginner text score.
pub fn parse_score_file<S: ScoreSource + ?Sized>(
    source: &mut S,
) -> Result<TextScore, MusicMachineError> {
    parse_score(&read_score_text(source)?)
}

/// Read and parse a portable multi-track score.
pub fn parse_portable_score_file<S: ScoreSource + ?Sized>(
    source: &mut S,
) -> Result<PortableScore, MusicMachineError> {
    parse_portable_score(&read_score_text(source)?)
}

/// Render a beginner text score as RIFF/WAVE into `sink`; returns bytes written.
pub fn render_score_to_wav_file<S: WavByteSink + ?Sized>(
    score: &TextScore,
    sink: &mut S,
    max_sample_count: usize,
) -> Result<usize, MusicMachineError> {
    let rendered = render_score_to_pcm(score, max_sample_count)?;
    Ok(write_wav(sink, &rendered.pcm_buffer)?)
}

/// Render a portable score as RIFF/WAVE into `sink`; returns bytes written.
pub fn render_portable_score_to_wav_file<S: WavByteSink + ?Sized>(
    score: &PortableScore,
    sink: &mut S,
    max_sample_count: usize,
) -> Result<usize, MusicMachineError> {
    let rendered = render_portable_score_to_pcm(score, max_sample_count)?;
    Ok(write_wav(sink, &rendered.pcm_buffer)?)
}
