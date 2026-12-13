//! Multi-track DAW studio session engine composing timeline scheduling,
//! 18 instruments, per-track EQ/dynamics/FX, `StudioMixer`, `SafetyLimiter`,
//! and stereo 16-bit WAV bounce (`DAW07`).

use std::cmp::Ordering;
use std::f64::consts::FRAC_1_SQRT_2;

use daw_envelope_lfo::{LfoConfig, LfoEngine, LfoPolarity, LfoRate, LfoWaveform, OnePoleSmoother, TempoDivision};
use daw_eq_dynamics::{
    Compressor, CompressorConfig, DetectionMode, EqBand, EqBandType, EqTopology, ParametricEq,
};
use daw_mixer::{
    db_to_linear, AudioBlock, ChannelStrip, SafetyLimiter, SafetyLimiterConfig, SoloMode,
    StudioMixer,
};
use daw_time_fx::{DelayMode, FdnMatrix, FdnReverb, FdnReverbConfig, TapeDelay, TapeDelayConfig};
use daw_timeline::{TempoMap, TimeSignature, Transport, TransportState};
use indian_percussion::{parse_bols, Bol};
use pcm_audio::{to_wav_bytes, PcmAudio, PcmFormat, DEFAULT_FULL_SCALE_VOLTAGE};

use crate::error::{
    flush_denormal, flush_denormal_unchecked, validate_block_frames_u64, validate_finite_range,
    StudioError, MAX_BOUNCE_SECONDS, MAX_SAMPLE_RATE_HZ, MAX_TEMPO_BPM, MAX_WAV_SAMPLE_RATE_HZ,
    MAX_WAV_TOTAL_SAMPLES, MIN_PPQN, MIN_SAMPLE_RATE_HZ, MIN_TEMPO_BPM, SUB_BLOCK_FRAMES,
};
use crate::instrument::{InstrumentScratch, TrackInstrument};
use crate::json::{from_json, to_json};
use crate::model::{StudioProject, TrackFxConfig, TrackSpec};

#[derive(Debug, Clone, Copy, PartialEq)]
enum TrackEventKind {
    NoteOff {
        channel: u8,
        note: u8,
    },
    NoteOn {
        channel: u8,
        note: u8,
        velocity: f64,
        pitch_bend_cents: f64,
    },
    BolStrike {
        bol: Bol,
        velocity: f64,
    },
}

impl TrackEventKind {
    fn sort_priority(self) -> u8 {
        match self {
            Self::NoteOff { .. } => 0,
            Self::NoteOn { .. } => 1,
            Self::BolStrike { .. } => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ScheduledTrackEvent {
    sample_offset: u64,
    track_idx: usize,
    kind: TrackEventKind,
}

/// Live DSP runtime for one [`TrackSpec`].
struct TrackRuntime {
    spec: TrackSpec,
    instrument: TrackInstrument,
    eq: ParametricEq,
    compressor: Compressor,
    delay: TapeDelay,
    reverb: FdnReverb,
    gain_smoother: OnePoleSmoother,
    lfo: LfoEngine,
    buf_l: Vec<f64>,
    buf_r: Vec<f64>,
}

impl TrackRuntime {
    fn new(
        spec: TrackSpec,
        sample_rate_hz: f64,
        tempo_bpm: f64,
        track_idx: usize,
    ) -> Result<Self, StudioError> {
        let seed = 0xD407_0000_0000_0001_u64
            .wrapping_add((track_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let instrument = TrackInstrument::new(spec.instrument, sample_rate_hz, seed)?;
        let eq = build_eq(sample_rate_hz, &spec.fx)?;
        let compressor = build_compressor(sample_rate_hz, &spec.fx)?;
        let delay = build_delay(sample_rate_hz, &spec.fx)?;
        let reverb = build_reverb(sample_rate_hz, &spec.fx)?;

        let gain_linear = db_to_linear(spec.gain_db)
            .map_err(|e| StudioError::MixerFailure(format!("track gain_db: {e}")))?;
        let gain_smoother = OnePoleSmoother::new(sample_rate_hz, 0.005, gain_linear)
            .map_err(|e| StudioError::MixerFailure(format!("gain smoother: {e}")))?;
        let lfo = LfoEngine::new(
            sample_rate_hz,
            LfoConfig {
                waveform: LfoWaveform::Sine,
                rate: LfoRate::TempoSync {
                    bpm: tempo_bpm,
                    division: TempoDivision::Quarter,
                },
                phase_offset: 0.0,
                polarity: LfoPolarity::Bipolar,
                seed,
            },
        )
        .map_err(|e| StudioError::MixerFailure(format!("LFO engine: {e}")))?;

        Ok(Self {
            spec,
            instrument,
            eq,
            compressor,
            delay,
            reverb,
            gain_smoother,
            lfo,
            buf_l: vec![0.0; SUB_BLOCK_FRAMES],
            buf_r: vec![0.0; SUB_BLOCK_FRAMES],
        })
    }

    fn reset(&mut self) {
        self.instrument.reset();
        self.eq.reset();
        self.compressor.reset();
        self.delay.reset();
        self.reverb.reset();
        self.lfo.reset_phase();
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
    }
}

fn build_eq(sr: f64, fx: &TrackFxConfig) -> Result<ParametricEq, StudioError> {
    let high_freq = (0.40 * sr).clamp(500.0, 6_000.0);
    let mid_freq = (0.25 * sr).clamp(200.0, 1_000.0);
    let low_freq = (0.10 * sr).clamp(40.0, 120.0);
    let q = FRAC_1_SQRT_2;
    let bands = [
        EqBand {
            enabled: fx.eq_low_gain_db != 0.0,
            band_type: EqBandType::LowShelf,
            topology: EqTopology::ZdfSvf,
            freq_hz: low_freq,
            q,
            gain_db: fx.eq_low_gain_db,
        },
        EqBand {
            enabled: fx.eq_mid_gain_db != 0.0,
            band_type: EqBandType::Peaking,
            topology: EqTopology::ZdfSvf,
            freq_hz: mid_freq,
            q,
            gain_db: fx.eq_mid_gain_db,
        },
        EqBand {
            enabled: fx.eq_high_gain_db != 0.0,
            band_type: EqBandType::HighShelf,
            topology: EqTopology::ZdfSvf,
            freq_hz: high_freq,
            q,
            gain_db: fx.eq_high_gain_db,
        },
    ];
    ParametricEq::new(sr, 2, &bands)
        .map_err(|e| StudioError::MixerFailure(format!("ParametricEq: {e}")))
}

fn build_compressor(sr: f64, fx: &TrackFxConfig) -> Result<Compressor, StudioError> {
    Compressor::new(
        sr,
        2,
        CompressorConfig {
            mode: DetectionMode::Peak,
            threshold_db: fx.comp_threshold_db,
            ratio: fx.comp_ratio,
            knee_db: 6.0,
            attack_ms: 8.0,
            release_ms: 80.0,
            makeup_db: 0.0,
            lookahead_ms: 0.0,
            rms_window_ms: 10.0,
            link_channels: true,
        },
    )
    .map_err(|e| StudioError::MixerFailure(format!("Compressor: {e}")))
}

fn build_delay(sr: f64, fx: &TrackFxConfig) -> Result<TapeDelay, StudioError> {
    TapeDelay::new(
        sr,
        2,
        TapeDelayConfig {
            mode: DelayMode::Stereo,
            delay_seconds: fx.delay_seconds,
            right_delay_seconds: None,
            feedback: fx.delay_feedback,
            damping_hz: Some((0.40 * sr).min(4_500.0)),
            wow_flutter_rate_hz: 0.4,
            wow_flutter_depth_ms: 0.25,
            saturation_drive: 0.5,
            mix: fx.delay_mix,
        },
    )
    .map_err(|e| StudioError::MixerFailure(format!("TapeDelay: {e}")))
}

fn build_reverb(sr: f64, fx: &TrackFxConfig) -> Result<FdnReverb, StudioError> {
    FdnReverb::new(
        sr,
        2,
        FdnReverbConfig {
            matrix: FdnMatrix::Hadamard,
            rt60_seconds: fx.reverb_rt60,
            room_size: 1.0,
            damping_hz: Some((0.40 * sr).min(5_500.0)),
            pre_delay_ms: 10.0,
            mix: fx.reverb_mix,
        },
    )
    .map_err(|e| StudioError::MixerFailure(format!("FdnReverb: {e}")))
}

/// Convert an absolute timeline tick to a deterministic sample offset using checked `u128` math.
fn tick_to_sample_offset(
    abs_tick: u64,
    sample_rate_hz: f64,
    tempo_bpm: f64,
    ppqn: u16,
) -> Result<u64, StudioError> {
    let sr_micro = (sample_rate_hz * 1_000.0).round() as u128;
    let bpm_micro = (tempo_bpm * 1_000.0).round() as u128;
    let den = u128::from(ppqn)
        .checked_mul(bpm_micro)
        .ok_or_else(|| StudioError::ArithmeticOverflow("tick_to_sample denominator".to_string()))?;
    if den == 0 {
        return Err(StudioError::InvalidParameter(
            "ppqn * tempo_bpm must be non-zero".to_string(),
        ));
    }
    let num = u128::from(abs_tick)
        .checked_mul(60_u128)
        .and_then(|v| v.checked_mul(sr_micro))
        .ok_or_else(|| StudioError::ArithmeticOverflow("tick_to_sample numerator".to_string()))?;
    u64::try_from(num / den)
        .map_err(|_| StudioError::ArithmeticOverflow("sample offset exceeds u64".to_string()))
}

fn build_schedule(project: &StudioProject) -> Result<Vec<ScheduledTrackEvent>, StudioError> {
    let mut events = Vec::new();
    let sr = project.sample_rate_hz;
    let bpm = project.tempo_bpm;
    let ppqn = project.ppqn;

    for (track_idx, track) in project.tracks.iter().enumerate() {
        for clip in &track.clips {
            let clip_end_tick = clip
                .start_tick
                .checked_add(clip.duration_ticks)
                .ok_or_else(|| StudioError::ArithmeticOverflow("clip end tick".to_string()))?;

            for note in &clip.notes {
                let on_tick = clip
                    .start_tick
                    .checked_add(note.start_tick)
                    .ok_or_else(|| StudioError::ArithmeticOverflow("note start tick".to_string()))?;
                if on_tick >= clip_end_tick {
                    continue;
                }
                let raw_off = on_tick
                    .checked_add(note.duration_ticks)
                    .ok_or_else(|| StudioError::ArithmeticOverflow("note end tick".to_string()))?;
                let off_tick = raw_off.min(clip_end_tick);
                let on_sample = tick_to_sample_offset(on_tick, sr, bpm, ppqn)?;
                let mut off_sample = tick_to_sample_offset(off_tick, sr, bpm, ppqn)?;
                if off_sample <= on_sample {
                    off_sample = on_sample.saturating_add(1);
                }

                let vel = (f64::from(note.velocity) / 127.0).clamp(0.0, 1.0);
                events.push(ScheduledTrackEvent {
                    sample_offset: on_sample,
                    track_idx,
                    kind: TrackEventKind::NoteOn {
                        channel: track.midi_channel,
                        note: note.note,
                        velocity: vel,
                        pitch_bend_cents: note.pitch_bend_cents,
                    },
                });
                events.push(ScheduledTrackEvent {
                    sample_offset: off_sample,
                    track_idx,
                    kind: TrackEventKind::NoteOff {
                        channel: track.midi_channel,
                        note: note.note,
                    },
                });
            }

            if let Some(bols_str) = &clip.bols {
                if !bols_str.trim().is_empty() {
                    let seq = parse_bols(bols_str)
                        .map_err(|e| StudioError::InvalidParameter(format!("invalid bols: {e}")))?;
                    for ev in seq.events {
                        if matches!(ev.bol, Bol::Rest) {
                            continue;
                        }
                        let tick_offset_f = ev.beat_offset * f64::from(ppqn);
                        if !tick_offset_f.is_finite() || tick_offset_f < 0.0 {
                            continue;
                        }
                        let tick_offset = tick_offset_f.round() as u64;
                        let ev_tick = clip
                            .start_tick
                            .checked_add(tick_offset)
                            .ok_or_else(|| {
                                StudioError::ArithmeticOverflow("bol event tick".to_string())
                            })?;
                        if ev_tick >= clip_end_tick {
                            continue;
                        }
                        let sample_offset = tick_to_sample_offset(ev_tick, sr, bpm, ppqn)?;
                        events.push(ScheduledTrackEvent {
                            sample_offset,
                            track_idx,
                            kind: TrackEventKind::BolStrike {
                                bol: ev.bol,
                                velocity: ev.velocity,
                            },
                        });
                    }
                }
            }
        }
    }

    events.sort_by(|a, b| {
        match a.sample_offset.cmp(&b.sample_offset) {
            Ordering::Equal => a.kind.sort_priority().cmp(&b.kind.sort_priority()),
            ord => ord,
        }
    });
    Ok(events)
}

fn build_mixer(tracks: &[TrackRuntime], frames: usize, sr: f64) -> Result<StudioMixer, StudioError> {
    let mut mixer = StudioMixer::new(2, frames, sr, 1)
        .map_err(|e| StudioError::MixerFailure(format!("StudioMixer::new: {e}")))?;
    let mut any_solo = false;
    for (idx, tr) in tracks.iter().enumerate() {
        let mut strip = ChannelStrip::new(0)
            .map_err(|e| StudioError::MixerFailure(format!("ChannelStrip::new: {e}")))?;
        strip
            .set_gain_db(tr.spec.gain_db)
            .map_err(|e| StudioError::MixerFailure(format!("strip gain_db: {e}")))?;
        strip
            .set_pan(tr.spec.pan)
            .map_err(|e| StudioError::MixerFailure(format!("strip pan: {e}")))?;
        strip.set_mute(tr.spec.mute);
        let strip_idx = mixer
            .add_strip(strip)
            .map_err(|e| StudioError::MixerFailure(format!("add_strip: {e}")))?;
        if tr.spec.solo {
            any_solo = true;
            mixer
                .set_strip_solo(strip_idx, true, SoloMode::Multi)
                .map_err(|e| StudioError::MixerFailure(format!("set_strip_solo: {e}")))?;
        }
        let _ = idx;
    }
    let _ = any_solo;
    Ok(mixer)
}

/// Pure, deterministic multi-track DAW studio session engine (`DAW07`).
pub struct StudioSession {
    project: StudioProject,
    transport: Transport,
    tempo_map: TempoMap,
    tracks: Vec<TrackRuntime>,
    events: Vec<ScheduledTrackEvent>,
    event_cursor: usize,
    sample_cursor: u64,
    mixer: StudioMixer,
    limiter: SafetyLimiter,
    scratch: InstrumentScratch,
    mix_blocks: Vec<AudioBlock>,
    master_block: AudioBlock,
}

impl StudioSession {
    /// Construct an empty studio session at `(sample_rate_hz, tempo_bpm, ppqn)`.
    pub fn new(sample_rate_hz: f64, tempo_bpm: f64, ppqn: u16) -> Result<Self, StudioError> {
        let valid_sr = validate_finite_range(
            "sample_rate_hz",
            sample_rate_hz,
            MIN_SAMPLE_RATE_HZ,
            MAX_SAMPLE_RATE_HZ,
        )?;
        let valid_bpm =
            validate_finite_range("tempo_bpm", tempo_bpm, MIN_TEMPO_BPM, MAX_TEMPO_BPM)?;
        let project = StudioProject::new("studio-session", "Studio Session", valid_sr, valid_bpm, ppqn)?;
        Self::from_project(project)
    }

    /// Construct a complete validated [`StudioSession`] from a [`StudioProject`].
    pub fn from_project(project: StudioProject) -> Result<Self, StudioError> {
        let project = project.validate()?;
        let sr = project.sample_rate_hz;
        let bpm = project.tempo_bpm;
        let ppqn = project.ppqn.max(MIN_PPQN);

        let _sig = TimeSignature::new(project.time_sig_num, project.time_sig_den)
            .map_err(|e| StudioError::InvalidParameter(format!("TimeSignature: {e}")))?;
        let mut transport = Transport::new(ppqn, sr, bpm)
            .map_err(|e| StudioError::InvalidParameter(format!("Transport: {e}")))?;
        transport.set_state(TransportState::Playing);
        let tempo_map = TempoMap::new(bpm)
            .map_err(|e| StudioError::InvalidParameter(format!("TempoMap: {e}")))?;

        let mut tracks = Vec::with_capacity(project.tracks.len());
        for (idx, spec) in project.tracks.iter().enumerate() {
            tracks.push(TrackRuntime::new(spec.clone(), sr, bpm, idx)?);
        }

        let events = build_schedule(&project)?;
        let mixer = build_mixer(&tracks, SUB_BLOCK_FRAMES, sr)?;
        let limiter = SafetyLimiter::new(
            2,
            sr,
            SafetyLimiterConfig {
                ceiling_linear: 0.99,
                lookahead_seconds: 0.0,
                release_seconds: 0.05,
            },
        )
        .map_err(|e| StudioError::MixerFailure(format!("SafetyLimiter: {e}")))?;

        let mut mix_blocks = Vec::with_capacity(tracks.len());
        for _ in 0..tracks.len() {
            mix_blocks.push(
                AudioBlock::new(2, SUB_BLOCK_FRAMES, sr)
                    .map_err(|e| StudioError::MixerFailure(format!("AudioBlock: {e}")))?,
            );
        }
        let master_block = AudioBlock::new(2, SUB_BLOCK_FRAMES, sr)
            .map_err(|e| StudioError::MixerFailure(format!("master AudioBlock: {e}")))?;

        Ok(Self {
            project,
            transport,
            tempo_map,
            tracks,
            events,
            event_cursor: 0,
            sample_cursor: 0,
            mixer,
            limiter,
            scratch: InstrumentScratch::new(),
            mix_blocks,
            master_block,
        })
    }

    /// Transactionally parse JSON, validate the project, and replace `self` only if valid.
    pub fn load_project_json(&mut self, json: &str) -> Result<(), StudioError> {
        let project = from_json(json)?;
        let next = Self::from_project(project)?;
        *self = next;
        Ok(())
    }

    /// Serialize the current project to canonical compact JSON.
    pub fn to_project_json(&self) -> Result<String, StudioError> {
        to_json(&self.project)
    }

    /// Read-only access to the active [`StudioProject`].
    #[must_use]
    pub fn project(&self) -> &StudioProject {
        &self.project
    }

    /// Read-only access to the underlying `daw-timeline` [`Transport`].
    #[must_use]
    pub fn transport(&self) -> &Transport {
        &self.transport
    }

    /// Read-only access to the underlying `daw-timeline` [`TempoMap`].
    #[must_use]
    pub fn tempo_map(&self) -> &TempoMap {
        &self.tempo_map
    }

    /// Current playback sample cursor.
    #[must_use]
    pub fn sample_cursor(&self) -> u64 {
        self.sample_cursor
    }

    /// Reset playback position and all DSP/instrument/limiter states deterministically to sample `0`.
    pub fn reset_playback(&mut self) {
        if let Ok(fresh) = Self::from_project(self.project.clone()) {
            *self = fresh;
        } else {
            self.event_cursor = 0;
            self.sample_cursor = 0;
            self.transport.set_state(TransportState::Stopped);
            self.transport.set_state(TransportState::Playing);
            for tr in &mut self.tracks {
                tr.reset();
            }
            self.limiter.reset();
        }
    }

    /// Render stereo audio into `left` and `right` (`1..=MAX_BLOCK_FRAMES`, matching lengths),
    /// chunking internally at `<= SUB_BLOCK_FRAMES = 4096`, guaranteeing finite FTZ-clean samples
    /// strictly bounded within `[-1.0, 1.0]`.
    pub fn render_block(&mut self, left: &mut [f64], right: &mut [f64]) -> Result<(), StudioError> {
        if left.len() != right.len() {
            return Err(StudioError::InvalidParameter(format!(
                "left len ({}) != right len ({})",
                left.len(),
                right.len()
            )));
        }
        let total_frames = validate_block_frames_u64(left.len() as u64)? as usize;
        let _ = self
            .sample_cursor
            .checked_add(total_frames as u64)
            .ok_or_else(|| StudioError::ArithmeticOverflow("sample cursor overflow".to_string()))?;

        let mut offset = 0usize;
        while offset < total_frames {
            let sub_len = (total_frames - offset).min(SUB_BLOCK_FRAMES);
            self.render_sub_block(
                sub_len,
                &mut left[offset..offset + sub_len],
                &mut right[offset..offset + sub_len],
            )?;
            offset += sub_len;
        }
        Ok(())
    }

    fn render_sub_block(
        &mut self,
        sub_len: usize,
        out_l: &mut [f64],
        out_r: &mut [f64],
    ) -> Result<(), StudioError> {
        let block_start = self.sample_cursor;
        let block_end = block_start
            .checked_add(sub_len as u64)
            .ok_or_else(|| StudioError::ArithmeticOverflow("sample cursor overflow".to_string()))?;

        // 1. Dispatch sample-accurate events and render each track into its planar scratch buffers.
        let mut local_pos = 0usize;
        while local_pos < sub_len {
            let abs_pos = block_start + local_pos as u64;
            while self.event_cursor < self.events.len()
                && self.events[self.event_cursor].sample_offset <= abs_pos
            {
                let ev = self.events[self.event_cursor];
                self.event_cursor += 1;
                if let Some(tr) = self.tracks.get_mut(ev.track_idx) {
                    match ev.kind {
                        TrackEventKind::NoteOn {
                            channel,
                            note,
                            velocity,
                            pitch_bend_cents,
                        } => {
                            tr.instrument
                                .note_on(channel, note, velocity, pitch_bend_cents)?;
                        }
                        TrackEventKind::NoteOff { channel, note } => {
                            tr.instrument.note_off(channel, note)?;
                        }
                        TrackEventKind::BolStrike { bol, velocity } => {
                            tr.instrument.trigger_bol(bol, velocity)?;
                        }
                    }
                }
            }

            let next_event_sample = self
                .events
                .get(self.event_cursor)
                .map(|e| e.sample_offset)
                .unwrap_or(block_end)
                .min(block_end);
            let span = (next_event_sample.saturating_sub(abs_pos) as usize).max(1);
            let span = span.min(sub_len - local_pos);

            for tr in &mut self.tracks {
                tr.instrument.render_span(
                    &mut tr.buf_l[local_pos..local_pos + span],
                    &mut tr.buf_r[local_pos..local_pos + span],
                    &mut self.scratch,
                )?;
            }
            local_pos += span;
        }

        self.sample_cursor = block_end;

        if self.tracks.is_empty() {
            out_l.fill(0.0);
            out_r.fill(0.0);
            return Ok(());
        }

        // 2. Process per-track FX chains (EQ -> Compressor -> TapeDelay -> FdnReverb) and smoothers.
        for (idx, tr) in self.tracks.iter_mut().enumerate() {
            let l_slice = &mut tr.buf_l[..sub_len];
            let r_slice = &mut tr.buf_r[..sub_len];
            let _ = tr.lfo.next_sample();
            let _ = tr.gain_smoother.next_sample();

            tr.eq
                .process_block(&mut [l_slice, r_slice])
                .map_err(|e| StudioError::MixerFailure(format!("track {idx} EQ: {e}")))?;
            tr.compressor
                .process_block(&mut [l_slice, r_slice], None)
                .map_err(|e| StudioError::MixerFailure(format!("track {idx} compressor: {e}")))?;
            tr.delay
                .process_block(&mut [l_slice, r_slice])
                .map_err(|e| StudioError::MixerFailure(format!("track {idx} delay: {e}")))?;
            tr.reverb
                .process_block(&mut [l_slice, r_slice])
                .map_err(|e| StudioError::MixerFailure(format!("track {idx} reverb: {e}")))?;

            self.mix_blocks[idx] =
                AudioBlock::from_channels(self.project.sample_rate_hz, &[l_slice, r_slice])
                    .map_err(|e| StudioError::MixerFailure(format!("track {idx} block: {e}")))?;
        }

        // 3. Mix all tracks through StudioMixer and master SafetyLimiter.
        if self.mixer.frames() != sub_len {
            self.mixer = build_mixer(&self.tracks, sub_len, self.project.sample_rate_hz)?;
            self.master_block = AudioBlock::new(2, sub_len, self.project.sample_rate_hz)
                .map_err(|e| StudioError::MixerFailure(format!("master block: {e}")))?;
        }

        self.mixer
            .process(&self.mix_blocks, &mut self.master_block)
            .map_err(|e| StudioError::MixerFailure(format!("StudioMixer::process: {e}")))?;
        self.limiter
            .process_block(&mut self.master_block)
            .map_err(|e| StudioError::MixerFailure(format!("SafetyLimiter: {e}")))?;

        let master_l = self
            .master_block
            .channel(0)
            .map_err(|e| StudioError::MixerFailure(e.to_string()))?;
        let master_r = self
            .master_block
            .channel(1)
            .map_err(|e| StudioError::MixerFailure(e.to_string()))?;

        for i in 0..sub_len {
            let l = flush_denormal(master_l[i])?.clamp(-1.0, 1.0);
            let r = flush_denormal(master_r[i])?.clamp(-1.0, 1.0);
            out_l[i] = flush_denormal_unchecked(l);
            out_r[i] = flush_denormal_unchecked(r);
        }
        Ok(())
    }

    /// Deterministically reset playback, render `duration_seconds` of stereo audio in
    /// `<= SUB_BLOCK_FRAMES` chunks, and encode canonical 16-bit RIFF/WAVE bytes via `pcm-audio`.
    pub fn bounce_wav_bytes(&mut self, duration_seconds: f64) -> Result<Vec<u8>, StudioError> {
        if !duration_seconds.is_finite() {
            return Err(StudioError::NonFinite(
                "duration_seconds must be finite".to_string(),
            ));
        }
        if duration_seconds <= 0.0 {
            return Err(StudioError::InvalidParameter(format!(
                "duration_seconds must be > 0.0, got {duration_seconds}"
            )));
        }
        if duration_seconds > MAX_BOUNCE_SECONDS as f64 {
            return Err(StudioError::LimitExceeded(format!(
                "duration_seconds {duration_seconds} exceeds MAX_BOUNCE_SECONDS ({MAX_BOUNCE_SECONDS})"
            )));
        }

        let sr = self.project.sample_rate_hz;
        if sr > MAX_WAV_SAMPLE_RATE_HZ {
            return Err(StudioError::PcmFailure(format!(
                "sample_rate_hz {sr} exceeds MAX_WAV_SAMPLE_RATE_HZ ({MAX_WAV_SAMPLE_RATE_HZ})"
            )));
        }

        let total_frames_f64 = (duration_seconds * sr).round();
        if !total_frames_f64.is_finite() || total_frames_f64 < 1.0 {
            return Err(StudioError::InvalidParameter(
                "bounce duration produces zero audio frames".to_string(),
            ));
        }
        if total_frames_f64 > (usize::MAX as f64) {
            return Err(StudioError::ArithmeticOverflow(
                "bounce frame count exceeds usize".to_string(),
            ));
        }
        let total_frames = total_frames_f64 as usize;
        let total_samples = total_frames
            .checked_mul(2)
            .ok_or_else(|| StudioError::ArithmeticOverflow("stereo sample count".to_string()))?;
        if total_samples > MAX_WAV_TOTAL_SAMPLES {
            return Err(StudioError::LimitExceeded(format!(
                "stereo sample count {total_samples} exceeds MAX_WAV_TOTAL_SAMPLES ({MAX_WAV_TOTAL_SAMPLES})"
            )));
        }

        // Validate PCM container format upfront before resetting or rendering.
        let format = PcmFormat::new(sr, 2, 16, DEFAULT_FULL_SCALE_VOLTAGE)
            .map_err(|e| StudioError::PcmFailure(format!("PcmFormat: {e}")))?;
        let _ = format
            .integer_sample_rate()
            .map_err(|e| StudioError::PcmFailure(format!("integer_sample_rate: {e}")))?;

        let mut interleaved = Vec::with_capacity(total_samples);
        let mut chunk_l = vec![0.0_f64; SUB_BLOCK_FRAMES];
        let mut chunk_r = vec![0.0_f64; SUB_BLOCK_FRAMES];

        self.reset_playback();

        let mut rendered = 0usize;
        while rendered < total_frames {
            let n = (total_frames - rendered).min(SUB_BLOCK_FRAMES);
            self.render_block(&mut chunk_l[..n], &mut chunk_r[..n])?;
            for i in 0..n {
                interleaved.push(chunk_l[i]);
                interleaved.push(chunk_r[i]);
            }
            rendered += n;
        }

        let pcm = PcmAudio::from_f64_slice(&interleaved, format, 0.0)
            .map_err(|e| StudioError::PcmFailure(format!("PcmAudio: {e}")))?;
        to_wav_bytes(&pcm).map_err(|e| StudioError::PcmFailure(format!("to_wav_bytes: {e}")))
    }
}
