//! # `audio-time-pitch` — `AUD02` WSOLA Time-Stretch & Phase-Locked Phase Vocoder
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`,
//! streaming-safe time-stretching and formant-agnostic pitch-shifting DSP crate:
//!
//! - **WSOLA Time-Stretching** ([`WsolaTimeStretcher`], [`WsolaConfig`]):
//!   Ratio in `[0.25, 4.0]`, bounded similarity search window (`<= 1024`),
//!   periodic Hann COLA analysis/synthesis, per-channel across `1..=16`
//!   interleaved channels.
//! - **Phase-Locked Phase Vocoder** ([`PhaseVocoder`], [`PhaseVocoderConfig`]):
//!   STFT-based via `dsp-fft` and `dsp-stft::WindowType`, Laroche & Dolson
//!   identity phase-locking around spectral peaks, spectral-flux transient
//!   detection with phase reset, and 16-tap Hann-windowed anti-aliased sinc
//!   resampling for pitch shifting in `[-24.0, +24.0]` semitones.
//! - **Unified Processor & WAV Export** ([`TimePitchProcessor`],
//!   [`TimePitchConfig`], [`TimePitchMode`]): `process(&mut self, &[f64])`,
//!   `flush(&mut self)`, `render_offline`, `render_offline_wav` (via
//!   `pcm-audio`), and `measure_peak_frequency_hz` (via `dsp-stft`).
//!
//! ## Zero-CVE Security Invariants
//!
//! - **CWE-20**: Scalar parameters reject `NaN`, `±Inf`, and IEEE subnormals;
//!   audio inputs reject non-finite or `|x| > MAX_SAMPLE_AMPLITUDE`; outputs are
//!   finite, FTZ-canonicalized at `1e-30`, `-0.0 -> +0.0`, and bounded to
//!   `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]`.
//! - **CWE-190 / CWE-369 / CWE-789**: Zero divisors fail closed; checked
//!   `u64`/`usize` arithmetic validates output capacities before allocation.
//! - **CWE-400 / CWE-407 / CWE-674**: Bounded caps (`MAX_INPUT_FRAMES`,
//!   `MAX_OUTPUT_FRAMES`, `MAX_FRAME_SIZE`, `MAX_SEARCH_WINDOW`, `MAX_CHANNELS`),
//!   single shared per-call [`WorkBudget`] (`MAX_WORK_BUDGET`) charged at every
//!   loop level, zero recursion, and atomic rollback on any rejected call.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod error;
pub mod vocoder;
pub mod wsola;

pub use dsp_stft::WindowType;
pub use error::{
    canonicalize_input_sample, canonicalize_output_sample, checked_interleaved_len,
    checked_output_frames, checked_output_frames_u64, flush_denormal, validate_channels,
    validate_finite_non_subnormal, validate_frame_size, validate_pitch_semitones,
    validate_sample_rate, validate_search_window, validate_time_ratio,
    validate_transient_threshold, TimePitchError, WorkBudget, MAX_BUFFERED_INPUT_FRAMES,
    MAX_CHANNELS, MAX_FRAME_SIZE, MAX_INPUT_FRAMES, MAX_OUTPUT_FRAMES, MAX_PITCH_SEMITONES,
    MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_RATE_HZ, MAX_SEARCH_WINDOW, MAX_TIME_RATIO,
    MAX_TRANSIENT_THRESHOLD, MAX_WORK_BUDGET, MIN_CHANNELS, MIN_FRAME_SIZE, MIN_PITCH_SEMITONES,
    MIN_SAMPLE_RATE_HZ, MIN_TIME_RATIO, MIN_TRANSIENT_THRESHOLD, SUBNORMAL_THRESHOLD,
};
pub use vocoder::{PhaseVocoder, PhaseVocoderConfig};
pub use wsola::{WsolaConfig, WsolaTimeStretcher};

use dsp_stft::stft;
use pcm_audio::{
    compute_data_size, compute_wav_file_size, to_wav_bytes, PcmAudio, PcmFormat, DEFAULT_BIT_DEPTH,
    DEFAULT_FULL_SCALE_VOLTAGE, MAX_DURATION_SECONDS as PCM_MAX_DURATION_SECONDS,
    MAX_SAMPLES as PCM_MAX_SAMPLES,
};

/// Processing algorithm selected by [`TimePitchProcessor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimePitchMode {
    /// Waveform-Similarity Overlap-Add time-stretcher (pitch unchanged).
    Wsola,
    /// STFT Phase-Locked Phase Vocoder with transient phase reset & resampling.
    PhaseVocoder,
}

/// Unified configuration for [`TimePitchProcessor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimePitchConfig {
    /// Processing algorithm (`Wsola` or `PhaseVocoder`).
    pub mode: TimePitchMode,
    /// Audio sample rate in Hertz (`[8_000.0, 384_000.0]`).
    pub sample_rate_hz: f64,
    /// Interleaved channel count (`1..=16`).
    pub channels: usize,
    /// Time-stretch ratio (`[0.25, 4.0]`).
    pub time_ratio: f64,
    /// Pitch shift in semitones (`[-24.0, +24.0]`; must be `0.0` in `Wsola` mode).
    pub pitch_semitones: f64,
    /// Power-of-two analysis/synthesis frame size in `[64, 8_192]`.
    pub frame_size: usize,
    /// Half-width similarity search radius in `0..=1_024` (used in `Wsola` mode).
    pub search_window: usize,
    /// STFT window type (used in `PhaseVocoder` mode).
    pub window: WindowType,
    /// Enable Laroche & Dolson identity phase-locking (`PhaseVocoder` mode).
    pub phase_locking: bool,
    /// Enable spectral-flux transient phase reset (`PhaseVocoder` mode).
    pub transient_reset: bool,
    /// Spectral-flux transient threshold multiplier (`[1.0, 20.0]`).
    pub transient_threshold: f64,
}

impl Default for TimePitchConfig {
    fn default() -> Self {
        Self {
            mode: TimePitchMode::Wsola,
            sample_rate_hz: 48_000.0,
            channels: 1,
            time_ratio: 1.0,
            pitch_semitones: 0.0,
            frame_size: 1_024,
            search_window: 256,
            window: WindowType::Hann,
            phase_locking: true,
            transient_reset: true,
            transient_threshold: 2.5,
        }
    }
}

impl TimePitchConfig {
    /// Validate configuration parameters upfront.
    pub fn validate(&self) -> Result<Self, TimePitchError> {
        let sample_rate_hz = validate_sample_rate(self.sample_rate_hz)?;
        let channels = validate_channels(self.channels)?;
        let time_ratio = validate_time_ratio(self.time_ratio)?;
        let pitch_semitones = validate_pitch_semitones(self.pitch_semitones)?;
        let frame_size = validate_frame_size(self.frame_size)?;
        let search_window = validate_search_window(self.search_window)?;
        let transient_threshold = validate_transient_threshold(self.transient_threshold)?;
        if self.mode == TimePitchMode::Wsola && pitch_semitones != 0.0 {
            return Err(TimePitchError::InvalidParameter {
                field: "pitch_semitones",
                detail: "WSOLA mode does not pitch-shift; set pitch_semitones == 0.0 or use TimePitchMode::PhaseVocoder".to_string(),
            });
        }
        Ok(Self {
            mode: self.mode,
            sample_rate_hz,
            channels,
            time_ratio,
            pitch_semitones,
            frame_size,
            search_window,
            window: self.window,
            phase_locking: self.phase_locking,
            transient_reset: self.transient_reset,
            transient_threshold,
        })
    }
}

#[derive(Debug, Clone)]
enum ProcessorInner {
    Wsola(WsolaTimeStretcher),
    PhaseVocoder(PhaseVocoder),
}

/// Unified streaming-safe time-stretching and pitch-shifting processor (`AUD02`).
#[derive(Debug, Clone)]
pub struct TimePitchProcessor {
    mode: TimePitchMode,
    inner: ProcessorInner,
}

impl TimePitchProcessor {
    /// Construct a new [`TimePitchProcessor`] after validating `config`.
    pub fn new(config: TimePitchConfig) -> Result<Self, TimePitchError> {
        let v = config.validate()?;
        let inner = match v.mode {
            TimePitchMode::Wsola => ProcessorInner::Wsola(WsolaTimeStretcher::new(WsolaConfig {
                sample_rate_hz: v.sample_rate_hz,
                channels: v.channels,
                time_ratio: v.time_ratio,
                frame_size: v.frame_size,
                search_window: v.search_window,
            })?),
            TimePitchMode::PhaseVocoder => {
                ProcessorInner::PhaseVocoder(PhaseVocoder::new(PhaseVocoderConfig {
                    sample_rate_hz: v.sample_rate_hz,
                    channels: v.channels,
                    time_ratio: v.time_ratio,
                    pitch_semitones: v.pitch_semitones,
                    frame_size: v.frame_size,
                    window: v.window,
                    phase_locking: v.phase_locking,
                    transient_reset: v.transient_reset,
                    transient_threshold: v.transient_threshold,
                })?)
            }
        };
        Ok(Self {
            mode: v.mode,
            inner,
        })
    }

    /// Active processing mode.
    pub fn mode(&self) -> TimePitchMode {
        self.mode
    }

    /// Total input frames accepted since construction / `reset`.
    pub fn total_in_frames(&self) -> u64 {
        match &self.inner {
            ProcessorInner::Wsola(w) => w.total_in_frames(),
            ProcessorInner::PhaseVocoder(pv) => pv.total_in_frames(),
        }
    }

    /// Total output frames emitted since construction / `reset`.
    pub fn total_out_frames(&self) -> u64 {
        match &self.inner {
            ProcessorInner::Wsola(w) => w.total_out_frames(),
            ProcessorInner::PhaseVocoder(pv) => pv.total_out_frames(),
        }
    }

    /// Process an interleaved chunk of `f64` samples (`frames * channels`).
    /// Leaves state unchanged on error.
    pub fn process(&mut self, input: &[f64]) -> Result<Vec<f64>, TimePitchError> {
        match &mut self.inner {
            ProcessorInner::Wsola(w) => w.process(input),
            ProcessorInner::PhaseVocoder(pv) => pv.process(input),
        }
    }

    /// Flush remaining buffered audio at end of stream.
    /// Leaves state unchanged on error.
    pub fn flush(&mut self) -> Result<Vec<f64>, TimePitchError> {
        match &mut self.inner {
            ProcessorInner::Wsola(w) => w.flush(),
            ProcessorInner::PhaseVocoder(pv) => pv.flush(),
        }
    }

    /// Reset streaming buffers and cursors.
    pub fn reset(&mut self) {
        match &mut self.inner {
            ProcessorInner::Wsola(w) => w.reset(),
            ProcessorInner::PhaseVocoder(pv) => pv.reset(),
        }
    }

    /// Single-shot offline rendering helper.
    pub fn render_offline(
        config: TimePitchConfig,
        input: &[f64],
    ) -> Result<Vec<f64>, TimePitchError> {
        let v = config.validate()?;
        match v.mode {
            TimePitchMode::Wsola => WsolaTimeStretcher::render_offline(
                WsolaConfig {
                    sample_rate_hz: v.sample_rate_hz,
                    channels: v.channels,
                    time_ratio: v.time_ratio,
                    frame_size: v.frame_size,
                    search_window: v.search_window,
                },
                input,
            ),
            TimePitchMode::PhaseVocoder => PhaseVocoder::render_offline(
                PhaseVocoderConfig {
                    sample_rate_hz: v.sample_rate_hz,
                    channels: v.channels,
                    time_ratio: v.time_ratio,
                    pitch_semitones: v.pitch_semitones,
                    frame_size: v.frame_size,
                    window: v.window,
                    phase_locking: v.phase_locking,
                    transient_reset: v.transient_reset,
                    transient_threshold: v.transient_threshold,
                },
                input,
            ),
        }
    }

    /// Render offline and serialize the interleaved output as a canonical 16-bit
    /// PCM RIFF/WAVE byte buffer via `pcm-audio`.
    ///
    /// Validates all `pcm-audio` constraints (`channels <= 8`, integer sample rate
    /// `<= 192_000 Hz`, non-empty input, output sample count `<= pcm_audio::MAX_SAMPLES`,
    /// duration `<= pcm_audio::MAX_DURATION_SECONDS`, and WAV byte limits) **before**
    /// executing DSP rendering.
    pub fn render_offline_wav(
        config: TimePitchConfig,
        input: &[f64],
    ) -> Result<Vec<u8>, TimePitchError> {
        let v = config.validate()?;
        if !input.len().is_multiple_of(v.channels) {
            return Err(TimePitchError::ShapeMismatch {
                detail: format!(
                    "input length {} is not divisible by channels ({})",
                    input.len(),
                    v.channels
                ),
            });
        }
        let input_frames = input.len() / v.channels;
        if input_frames == 0 {
            return Err(TimePitchError::PcmExportError(
                "cannot export empty audio buffer to WAV".to_string(),
            ));
        }
        let ch_u16 = u16::try_from(v.channels).map_err(|_| TimePitchError::CheckedOverflow {
            field: "channels",
        })?;
        let pcm_format = PcmFormat::new(
            v.sample_rate_hz,
            ch_u16,
            DEFAULT_BIT_DEPTH,
            DEFAULT_FULL_SCALE_VOLTAGE,
        )
        .map_err(|e| TimePitchError::PcmExportError(e.to_string()))?;
        let _sr_u32 = pcm_format
            .integer_sample_rate()
            .map_err(|e| TimePitchError::PcmExportError(e.to_string()))?;

        let est_out_frames = checked_output_frames(input_frames, v.time_ratio)?;
        let est_total_samples = checked_interleaved_len(est_out_frames, v.channels)?;
        if est_total_samples > PCM_MAX_SAMPLES {
            return Err(TimePitchError::PcmExportError(format!(
                "estimated output sample count {est_total_samples} exceeds pcm-audio MAX_SAMPLES ({PCM_MAX_SAMPLES})"
            )));
        }
        let est_duration = (est_total_samples as f64) / v.sample_rate_hz;
        if !est_duration.is_finite() || est_duration > PCM_MAX_DURATION_SECONDS {
            return Err(TimePitchError::PcmExportError(format!(
                "estimated duration {est_duration:.3}s exceeds pcm-audio MAX_DURATION_SECONDS ({PCM_MAX_DURATION_SECONDS}s)"
            )));
        }
        let data_size = compute_data_size(est_out_frames as u64, ch_u16, 2)
            .map_err(|e| TimePitchError::PcmExportError(e.to_string()))?;
        let _wav_size = compute_wav_file_size(data_size.bytes)
            .map_err(|e| TimePitchError::PcmExportError(e.to_string()))?;

        let rendered = Self::render_offline(v, input)?;
        let pcm = PcmAudio::from_f64_slice(&rendered, pcm_format, 0.0)
            .map_err(|e| TimePitchError::PcmExportError(e.to_string()))?;
        to_wav_bytes(&pcm).map_err(|e| TimePitchError::PcmExportError(e.to_string()))
    }
}

/// Estimate dominant spectral peak frequency (in Hz) of a mono `f64` signal
/// using `dsp_stft::stft` and parabolic bin interpolation, bounded by [`WorkBudget`].
pub fn measure_peak_frequency_hz(
    signal: &[f64],
    sample_rate_hz: f64,
    n_fft: usize,
) -> Result<f64, TimePitchError> {
    let sr = validate_sample_rate(sample_rate_hz)?;
    let nf = validate_frame_size(n_fft)?;
    if signal.len() > MAX_INPUT_FRAMES {
        return Err(TimePitchError::LimitExceeded {
            limit: "MAX_INPUT_FRAMES",
            actual: signal.len() as u64,
            max: MAX_INPUT_FRAMES as u64,
        });
    }
    if signal.len() < nf {
        return Err(TimePitchError::InvalidParameter {
            field: "signal",
            detail: format!("signal length {} < n_fft {nf}", signal.len()),
        });
    }

    let mut budget = WorkBudget::default_budget();
    let mut sig_f32 = Vec::with_capacity(signal.len());
    for &s in signal {
        budget.charge(1)?;
        sig_f32.push(canonicalize_input_sample(s)? as f32);
    }

    let hop = (nf / 2).max(1);
    let spec = stft(&sig_f32, nf as u32, hop as u32, WindowType::Hann)
        .map_err(|e| TimePitchError::DspBackendError(e.to_string()))?;

    let bins = nf / 2 + 1;
    let frame_floats = bins * 2;
    let num_frames = spec.len() / frame_floats;
    if num_frames == 0 {
        return Err(TimePitchError::InvalidParameter {
            field: "signal",
            detail: "no STFT frames produced".to_string(),
        });
    }

    let mut avg_mag = vec![0.0_f64; bins];
    for frame in spec.chunks_exact(frame_floats) {
        budget.charge(1)?;
        for (k, slot) in avg_mag.iter_mut().enumerate() {
            budget.charge(1)?;
            let re = frame[2 * k] as f64;
            let im = frame[2 * k + 1] as f64;
            *slot += re.hypot(im);
        }
    }

    let mut peak_bin = 0_usize;
    let mut peak_val = -1.0_f64;
    for (k, &m) in avg_mag.iter().enumerate() {
        budget.charge(1)?;
        if m > peak_val {
            peak_val = m;
            peak_bin = k;
        }
    }

    let refined_bin = if peak_bin > 0 && peak_bin + 1 < bins {
        let alpha = avg_mag[peak_bin - 1];
        let beta = avg_mag[peak_bin];
        let gamma = avg_mag[peak_bin + 1];
        let denom = alpha - 2.0 * beta + gamma;
        if denom.abs() > 1.0e-18 {
            let delta = 0.5 * (alpha - gamma) / denom;
            (peak_bin as f64) + delta.clamp(-0.5, 0.5)
        } else {
            peak_bin as f64
        }
    } else {
        peak_bin as f64
    };

    Ok(refined_bin * sr / (nf as f64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sine_wave(freq_hz: f64, sr: f64, frames: usize, amp: f64) -> Vec<f64> {
        (0..frames)
            .map(|i| amp * (2.0 * PI * freq_hz * (i as f64) / sr).sin())
            .collect()
    }

    #[test]
    fn numeric_sanity_wsola_stretch_2x_keeps_440hz_and_doubles_length() {
        let sr = 48_000.0;
        let frames = 48_000;
        let input = sine_wave(440.0, sr, frames, 0.5);

        let out = TimePitchProcessor::render_offline(
            TimePitchConfig {
                mode: TimePitchMode::Wsola,
                sample_rate_hz: sr,
                channels: 1,
                time_ratio: 2.0,
                frame_size: 1_024,
                search_window: 256,
                ..TimePitchConfig::default()
            },
            &input,
        )
        .unwrap();

        assert_eq!(out.len(), 2 * frames);
        let measured = measure_peak_frequency_hz(&out[2048..out.len() - 2048], sr, 4_096).unwrap();
        assert!(
            (measured - 440.0).abs() <= 5.0,
            "expected ~440 Hz after 2.0x WSOLA stretch, got {measured:.3} Hz"
        );
    }

    #[test]
    fn numeric_sanity_phase_vocoder_pitch_plus_12_yields_880hz_at_original_length() {
        let sr = 48_000.0;
        let frames = 48_000;
        let input = sine_wave(440.0, sr, frames, 0.5);

        let out = TimePitchProcessor::render_offline(
            TimePitchConfig {
                mode: TimePitchMode::PhaseVocoder,
                sample_rate_hz: sr,
                channels: 1,
                time_ratio: 1.0,
                pitch_semitones: 12.0,
                frame_size: 2_048,
                phase_locking: true,
                transient_reset: true,
                ..TimePitchConfig::default()
            },
            &input,
        )
        .unwrap();

        assert_eq!(out.len(), frames);
        let measured = measure_peak_frequency_hz(&out[4096..out.len() - 4096], sr, 4_096).unwrap();
        assert!(
            (measured - 880.0).abs() <= 8.0,
            "expected ~880 Hz after +12 semitone shift, got {measured:.3} Hz"
        );
    }

    #[test]
    fn numeric_sanity_phase_vocoder_stretch_2x_keeps_440hz() {
        let sr = 48_000.0;
        let frames = 24_000;
        let input = sine_wave(440.0, sr, frames, 0.5);

        let out = PhaseVocoder::render_offline(
            PhaseVocoderConfig {
                sample_rate_hz: sr,
                channels: 1,
                time_ratio: 2.0,
                pitch_semitones: 0.0,
                frame_size: 2_048,
                ..PhaseVocoderConfig::default()
            },
            &input,
        )
        .unwrap();

        assert_eq!(out.len(), 2 * frames);
        let measured = measure_peak_frequency_hz(&out[4096..out.len() - 4096], sr, 4_096).unwrap();
        assert!(
            (measured - 440.0).abs() <= 5.0,
            "expected ~440 Hz after 2.0x PhaseVocoder stretch, got {measured:.3} Hz"
        );
    }

    #[test]
    fn multichannel_16ch_and_streaming_chunks_match_finite_hygienic_output() {
        let sr = 48_000.0;
        let ch = MAX_CHANNELS;
        let frames = 2_048;
        let mut interleaved = vec![0.0_f64; frames * ch];
        for f in 0..frames {
            for c in 0..ch {
                let freq = 220.0 + 20.0 * (c as f64);
                interleaved[f * ch + c] = 0.25 * (2.0 * PI * freq * (f as f64) / sr).sin();
            }
        }

        let mut proc = WsolaTimeStretcher::new(WsolaConfig {
            sample_rate_hz: sr,
            channels: ch,
            time_ratio: 1.5,
            frame_size: 512,
            search_window: 128,
        })
        .unwrap();

        let mut streamed = Vec::new();
        for chunk in interleaved.chunks(500 * ch) {
            streamed.extend(proc.process(chunk).unwrap());
        }
        streamed.extend(proc.flush().unwrap());

        assert_eq!(streamed.len(), ((frames as f64) * 1.5).round() as usize * ch);
        for &s in &streamed {
            assert!(s.is_finite());
            assert!(s == 0.0 || s.abs() >= SUBNORMAL_THRESHOLD);
            assert!(s.abs() <= MAX_SAMPLE_AMPLITUDE);
            assert_ne!(s.to_bits(), (-0.0_f64).to_bits());
        }
    }

    #[test]
    fn transient_detection_resets_phase_and_preserves_impulse_energy() {
        let sr = 48_000.0;
        let frames = 8_192;
        let mut input = vec![0.0_f64; frames];
        // Sharp percussive transient burst at sample 4096.
        for (i, s) in input.iter_mut().enumerate().skip(4096).take(64) {
            *s = 0.9 * (-(i as f64 - 4096.0) / 16.0).exp();
        }
        let out = PhaseVocoder::render_offline(
            PhaseVocoderConfig {
                sample_rate_hz: sr,
                channels: 1,
                time_ratio: 1.5,
                pitch_semitones: 0.0,
                frame_size: 512,
                phase_locking: true,
                transient_reset: true,
                transient_threshold: 2.0,
            ..PhaseVocoderConfig::default()
            },
            &input,
        )
        .unwrap();
        assert_eq!(out.len(), 12_288);
        let peak = out.iter().fold(0.0_f64, |acc, &x| acc.max(x.abs()));
        assert!(peak > 0.25, "transient burst smeared away: peak={peak}");
    }

    #[test]
    fn wav_export_produces_valid_riff_wave() {
        let sr = 48_000.0;
        let input = sine_wave(440.0, sr, 4_800, 0.4);
        let wav = TimePitchProcessor::render_offline_wav(
            TimePitchConfig {
                mode: TimePitchMode::Wsola,
                sample_rate_hz: sr,
                channels: 1,
                time_ratio: 1.25,
                frame_size: 512,
                search_window: 128,
                ..TimePitchConfig::default()
            },
            &input,
        )
        .unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
    }
}