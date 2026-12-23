//! Audio-to-MIDI / MPE transcription bridging `music-analysis` and `midi-core` (`AUD09`).

use midi_core::MidiFile;
use music_analysis::{
    detect_onsets, frequency_to_note, hps_pitch, rms_energy, yin_pitch, DEFAULT_A4_HZ,
};

use crate::budget::WorkBudget;
use crate::error::{
    canonicalize_f64, validate_bpm, validate_channel, validate_finite_range,
    validate_positive_finite, validate_ppqn, validate_sample_rate, MidiEditError,
    MAX_AUDIO_SAMPLES, MAX_EVENTS, MAX_MPE_BEND_RANGE_SEMITONES, MAX_TICK,
};
use crate::note::{notes_to_midi_file, PianoRollNote};
use crate::quantize::quantize_tick_swung_checked;
use crate::scale_snap::{snap_notes_to_scale, ScaleSnapMode, TuningOutputMode};

/// Configuration for [`transcribe_audio_to_notes`].
#[derive(Debug, Clone, PartialEq)]
pub struct AudioTranscriptionConfig {
    /// Target tempo in BPM (`[1.0, 1000.0]`).
    pub bpm: f64,
    /// Pulses per quarter note (`1..=32_767`).
    pub ppqn: u16,
    /// Target MIDI channel (`0..=15`).
    pub channel: u8,
    /// Optional rhythmic grid spacing in ticks for start-tick quantization.
    pub quantize_grid_ticks: Option<u64>,
    /// Quantize strength (`0.0..=1.0`).
    pub quantize_strength: f64,
    /// Emit microtonal MPE pitch-bend offsets derived from YIN/HPS cent deviations.
    pub use_mpe: bool,
    /// MPE pitch-bend range in semitones (`1..=96`, default `48`).
    pub mpe_bend_range_semitones: u8,
    /// Optional scale/raga snap applied to transcribed notes.
    pub scale_snap: Option<ScaleSnapMode>,
    /// Onset detector adaptive threshold multiplier (`(0.0, 10.0]`, default `1.5`).
    pub onset_threshold_factor: f64,
    /// Minimum refractory interval between onsets in seconds (`(0.0, 10.0]`, default `0.08`).
    pub min_onset_distance_seconds: f64,
    /// Reference A4 tuning in Hertz (`[100.0, 2000.0]`, default `440.0`).
    pub a4_hz: f64,
}

impl Default for AudioTranscriptionConfig {
    fn default() -> Self {
        Self {
            bpm: 120.0,
            ppqn: 480,
            channel: 0,
            quantize_grid_ticks: None,
            quantize_strength: 1.0,
            use_mpe: true,
            mpe_bend_range_semitones: 48,
            scale_snap: None,
            onset_threshold_factor: 1.5,
            min_onset_distance_seconds: 0.08,
            a4_hz: DEFAULT_A4_HZ,
        }
    }
}

impl AudioTranscriptionConfig {
    /// Validate all fields on `self`.
    pub fn validate(&self) -> Result<(), MidiEditError> {
        let _ = validate_bpm(self.bpm)?;
        let _ = validate_ppqn(self.ppqn)?;
        let _ = validate_channel(self.channel)?;
        if let Some(grid) = self.quantize_grid_ticks {
            if grid == 0 {
                return Err(MidiEditError::ZeroDivision {
                    field: "quantize_grid_ticks",
                });
            }
        }
        let _ = validate_finite_range("quantize_strength", self.quantize_strength, 0.0, 1.0)?;
        if self.mpe_bend_range_semitones == 0
            || self.mpe_bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES
        {
            return Err(MidiEditError::InvalidParameter {
                field: "mpe_bend_range_semitones",
                reason: format!(
                    "mpe_bend_range_semitones {} out of 1..={MAX_MPE_BEND_RANGE_SEMITONES}",
                    self.mpe_bend_range_semitones
                ),
            });
        }
        let _ = validate_positive_finite(
            "onset_threshold_factor",
            self.onset_threshold_factor,
            10.0,
        )?;
        let _ = validate_positive_finite(
            "min_onset_distance_seconds",
            self.min_onset_distance_seconds,
            10.0,
        )?;
        let _ = validate_finite_range("a4_hz", self.a4_hz, 100.0, 2_000.0)?;
        Ok(())
    }
}

/// Output of [`transcribe_audio_to_notes`].
#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptionResult {
    /// Extracted piano-roll notes.
    pub notes: Vec<PianoRollNote>,
    /// Validated Standard MIDI File (`midi_core::MidiFile`) containing the notes.
    pub midi_file: MidiFile,
}

/// Transcribe a finite mono audio sample buffer into [`PianoRollNote`]s and a
/// [`midi_core::MidiFile`] using `music-analysis` onset detection & YIN/HPS pitch tracking.
pub fn transcribe_audio_to_notes(
    samples: &[f64],
    sample_rate_hz: f64,
    config: &AudioTranscriptionConfig,
    budget: &mut WorkBudget,
) -> Result<TranscriptionResult, MidiEditError> {
    config.validate()?;
    let sr = validate_sample_rate(sample_rate_hz)?;
    if samples.is_empty() {
        return Err(MidiEditError::InvalidParameter {
            field: "samples",
            reason: "audio buffer must be non-empty".to_string(),
        });
    }
    if samples.len() > MAX_AUDIO_SAMPLES {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_AUDIO_SAMPLES",
            actual: samples.len() as u64,
            max: MAX_AUDIO_SAMPLES as u64,
        });
    }

    let mut clean = budget.alloc_vec::<f64>(samples.len(), samples.len() as u64)?;
    for &s in samples {
        let c = canonicalize_f64("samples", s)?;
        if c.abs() > 1.0e6 {
            return Err(MidiEditError::OutOfBounds {
                context: "audio sample magnitude exceeds 1.0e6",
            });
        }
        clean.push(c);
    }

    let overall_rms_work = clean.len() as u64;
    budget.check_available(overall_rms_work)?;
    budget.charge(overall_rms_work)?;
    let overall_rms = rms_energy(&clean)?;
    let mut notes = Vec::new();

    if overall_rms >= 1.0e-4 {
        let num_frames = if clean.len() < 1024 {
            1usize
        } else {
            1 + (clean.len() - 1024) / 512
        };
        let stft_alloc = clean
            .len()
            .checked_mul(12)
            .and_then(|v| v.checked_add(num_frames.checked_mul(513 * 16 + 64)?))
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "detect_onsets transient alloc",
            })?;
        let stft_work = (clean.len() as u64)
            .checked_mul(4)
            .and_then(|v| v.checked_add((num_frames as u64).checked_mul(10_240)?))
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "detect_onsets work",
            })?;
        budget.check_available(stft_work)?;
        budget.check_alloc(stft_alloc)?;
        budget.charge(stft_work)?;
        budget.charge_alloc(stft_alloc)?;

        let mut onsets = detect_onsets(
            &clean,
            sr,
            512,
            1024,
            config.onset_threshold_factor,
            config.min_onset_distance_seconds,
        )?;
        if onsets.is_empty() {
            onsets.push(0.0);
        }

        let total_dur_sec = (clean.len() as f64) / sr;
        let tps = (config.bpm * f64::from(config.ppqn)) / 60.0;
        let strength_milli = (config.quantize_strength * 1000.0).round().clamp(0.0, 1000.0) as u16;
        let max_win = ((3.0 * sr / 40.0).ceil() as usize).clamp(4_096, 16_384);

        let max_notes = onsets.len().min(MAX_EVENTS);
        notes = budget.alloc_vec::<PianoRollNote>(max_notes, max_notes as u64)?;

        for (idx, &t_start) in onsets.iter().enumerate() {
            if notes.len() >= MAX_EVENTS {
                break;
            }
            let t_next = if idx + 1 < onsets.len() {
                onsets[idx + 1]
            } else {
                total_dur_sec
            };

            let s_start = ((t_start * sr).round().max(0.0) as usize).min(clean.len());
            let s_end = ((t_next * sr).round().max(0.0) as usize).min(clean.len());
            if s_end.saturating_sub(s_start) < 64 {
                continue;
            }

            let slice = &clean[s_start..s_end];
            let skip = (slice.len() / 4).min((0.015 * sr) as usize);
            let stable = if slice.len() > skip + 32 {
                &slice[skip..]
            } else {
                slice
            };

            let pitch_slice = &stable[..stable.len().min(max_win)];
            let tau_max = (pitch_slice.len() / 2).min((sr / 40.0).ceil() as usize);
            let w_size = pitch_slice.len().saturating_sub(tau_max);
            let yin_work = ((tau_max as u64).saturating_mul(w_size as u64) / 4)
                .max(pitch_slice.len() as u64);
            let yin_alloc = (tau_max + 1).saturating_mul(16);
            budget.check_available(yin_work)?;
            budget.check_alloc(yin_alloc)?;
            budget.charge(yin_work)?;
            budget.charge_alloc(yin_alloc)?;

            let mut pitch_hz = yin_pitch(pitch_slice, sr, 40.0, 2000.0, 0.15)?;
            if pitch_hz <= 0.0 {
                let hps_work = 8_192 * 14;
                let hps_alloc = 8_192 * 24;
                budget.check_available(hps_work)?;
                budget.check_alloc(hps_alloc)?;
                budget.charge(hps_work)?;
                budget.charge_alloc(hps_alloc)?;
                pitch_hz = hps_pitch(pitch_slice, sr, 5, 40.0, 2000.0, None)?;
            }
            if pitch_hz <= 0.0 {
                continue;
            }

            let note_pitch = frequency_to_note(pitch_hz, config.a4_hz)?;
            if !(0..=127).contains(&note_pitch.midi) {
                continue;
            }

            let raw_start = (t_start * tps).round().max(0.0) as u64;
            let start_tick = if let Some(grid) = config.quantize_grid_ticks {
                quantize_tick_swung_checked(raw_start, grid, strength_milli, 0)?
            } else {
                raw_start.min(MAX_TICK - 1)
            };

            let seg_dur_ticks = (((t_next - t_start) * tps).round().max(1.0) as u64)
                .min(MAX_TICK.saturating_sub(start_tick))
                .max(1);

            let rms_work = stable.len() as u64;
            budget.check_available(rms_work)?;
            budget.charge(rms_work)?;
            let seg_rms = rms_energy(stable)?;
            let vel = ((seg_rms * 200.0).round().clamp(1.0, 127.0)) as u8;
            let bend_cents = if config.use_mpe {
                note_pitch.cents.clamp(-50.0, 50.0)
            } else {
                0.0
            };

            notes.push(PianoRollNote::with_mpe(
                start_tick,
                seg_dur_ticks,
                config.channel,
                note_pitch.midi as u8,
                vel,
                bend_cents,
                64,
                0,
            )?);
        }
    }

    if let Some(ref snap_mode) = config.scale_snap {
        if !notes.is_empty() {
            let tuning = if config.use_mpe {
                TuningOutputMode::MpeShrutiMicrotonal {
                    sa_hz: 261.625_565_300_598_6,
                    bend_range_semitones: config.mpe_bend_range_semitones,
                }
            } else {
                TuningOutputMode::TwelveTetMidi
            };
            notes = snap_notes_to_scale(&notes, snap_mode, tuning, budget)?;
        }
    }

    let mpe_opt = if config.use_mpe {
        Some(config.mpe_bend_range_semitones)
    } else {
        None
    };
    let midi_file = notes_to_midi_file(&notes, config.ppqn, config.bpm, mpe_opt, budget)?;
    Ok(TranscriptionResult { notes, midi_file })
}

/// Pre-extracted audio analysis frame for deterministic frame-to-MIDI transcription.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnalysisFrame {
    /// Timestamp in seconds (`>= 0.0`, monotonic non-decreasing).
    pub time_seconds: f64,
    /// Whether this frame marks a new note onset.
    pub is_onset: bool,
    /// Estimated fundamental pitch in Hz (`0.0` if unpitched/silent, or `> 0.0`).
    pub pitch_hz: f64,
    /// Frame RMS energy (`[0.0, 1.0]`).
    pub rms_amplitude: f64,
}

/// Configuration for [`transcribe_frames_to_notes`].
#[derive(Debug, Clone, PartialEq)]
pub struct FrameTranscriptionConfig {
    pub bpm: f64,
    pub ppqn: u16,
    pub channel: u8,
    pub use_mpe: bool,
    pub a4_hz: f64,
    pub min_rms_threshold: f64,
}

impl Default for FrameTranscriptionConfig {
    fn default() -> Self {
        Self {
            bpm: 120.0,
            ppqn: 480,
            channel: 0,
            use_mpe: true,
            a4_hz: DEFAULT_A4_HZ,
            min_rms_threshold: 0.01,
        }
    }
}

/// Convert pre-extracted [`AnalysisFrame`]s into [`PianoRollNote`]s using
/// `music_analysis::frequency_to_note`.
pub fn transcribe_frames_to_notes(
    frames: &[AnalysisFrame],
    config: &FrameTranscriptionConfig,
    budget: &mut WorkBudget,
) -> Result<Vec<PianoRollNote>, MidiEditError> {
    let bpm = validate_bpm(config.bpm)?;
    let ppqn = validate_ppqn(config.ppqn)?;
    let channel = validate_channel(config.channel)?;
    let a4_hz = validate_finite_range("a4_hz", config.a4_hz, 100.0, 2_000.0)?;
    let min_rms = validate_finite_range("min_rms_threshold", config.min_rms_threshold, 0.0, 1.0)?;

    if frames.len() > MAX_EVENTS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_EVENTS",
            actual: frames.len() as u64,
            max: MAX_EVENTS as u64,
        });
    }
    budget.check_available(frames.len() as u64)?;
    let mut prev_time = -1.0f64;
    for (idx, fr) in frames.iter().enumerate() {
        budget.charge(1)?;
        let t = validate_finite_range("time_seconds", fr.time_seconds, 0.0, 86_400.0)?;
        if idx > 0 && t < prev_time {
            return Err(MidiEditError::InvalidParameter {
                field: "time_seconds",
                reason: format!("frame timestamps must be non-decreasing at index {idx}"),
            });
        }
        prev_time = t;
        let _ = validate_finite_range("pitch_hz", fr.pitch_hz, 0.0, 96_000.0)?;
        let _ = validate_finite_range("rms_amplitude", fr.rms_amplitude, 0.0, 1.0)?;
    }

    let tps = (bpm * f64::from(ppqn)) / 60.0;
    let mut out = budget.alloc_vec::<PianoRollNote>(frames.len(), frames.len() as u64)?;

    let mut idx = 0usize;
    while idx < frames.len() {
        let fr = frames[idx];
        if (!fr.is_onset && idx > 0) || fr.pitch_hz <= 0.0 || fr.rms_amplitude < min_rms {
            idx += 1;
            continue;
        }
        let mut end_idx = idx + 1;
        while end_idx < frames.len()
            && !frames[end_idx].is_onset
            && frames[end_idx].rms_amplitude >= min_rms
        {
            end_idx += 1;
        }
        let t_end = if end_idx < frames.len() {
            frames[end_idx].time_seconds
        } else {
            frames[end_idx - 1].time_seconds + 0.1
        };

        let np = frequency_to_note(fr.pitch_hz, a4_hz)?;
        if (0..=127).contains(&np.midi) {
            let start_tick = ((fr.time_seconds * tps).round().max(0.0) as u64).min(MAX_TICK - 1);
            let dur_ticks = (((t_end - fr.time_seconds).max(0.01) * tps)
                .round()
                .max(1.0) as u64)
                .min(MAX_TICK.saturating_sub(start_tick))
                .max(1);
            let vel = ((fr.rms_amplitude * 127.0).round().clamp(1.0, 127.0)) as u8;
            let bend = if config.use_mpe {
                np.cents.clamp(-50.0, 50.0)
            } else {
                0.0
            };
            out.push(PianoRollNote::with_mpe(
                start_tick,
                dur_ticks,
                channel,
                np.midi as u8,
                vel,
                bend,
                64,
                0,
            )?);
        }
        idx = end_idx;
    }

    Ok(out)
}
