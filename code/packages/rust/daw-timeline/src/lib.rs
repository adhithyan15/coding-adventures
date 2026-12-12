//! # DAW Timeline, Piano-Roll Sequencer, Quantize/Swing & Tala Transport (`DAW04`)
//!
//! `daw-timeline` provides a pure, deterministic, `#![forbid(unsafe_code)]`,
//! zero-dependency DAW arrangement timeline and real-time block scheduler:
//!
//! - **Non-Destructive Arrangement & Piano-Roll** ([`clip`], [`timeline`]):
//!   `Timeline` (`MAX_TRACKS = 128`, `MAX_CLIPS = 8192`) with `Audio`/`Midi`/
//!   `Instrument`/`Automation` tracks, mute/solo-in-place, non-overlapping or
//!   layered clip placement, and non-destructive `split_clip`, `trim_clip`,
//!   `slip_clip`, and `set_clip_loop` operations that never mutate source
//!   clip buffers. Piano-roll [`NoteEvent`] validates channel, note, velocity,
//!   MPE pitch-bend/timbre/pressure, zero-duration guards, and same-`(channel, note)`
//!   non-overlap.
//! - **Quantize & Swing Engine** ([`quantize`]):
//!   Deterministic `1/1`..`1/64` (Straight/Triplet/Dotted) grid quantization
//!   with strength `[0.0, 1.0]` and MPC-style swing `[0.0, 0.75]` using
//!   overflow-safe integer tick math.
//! - **Bar / Beat / Tala Transport & Tempo Map** ([`transport`]):
//!   `Stopped`/`Playing`/`Paused`/`Recording` transport, cycle loop region,
//!   validated time signatures (`den in {1,2,4,8,16,32}`), Indian *Tala*
//!   beat-cycle grid (*Teental* 16, *Jhaptaal* 10, *Rupak* 7, *Adi* 8, etc.),
//!   and piecewise-constant / linear-ramp `TempoMap` (`tempo_bpm in [20.0, 400.0]`).
//! - **Sample-Accurate Zero-Allocation Block Scheduler**:
//!   [`Timeline::schedule_block`] emits sample-accurate `[0, block_frames)`
//!   events across tempo changes and loop wrap boundaries into caller-provided
//!   slices with zero heap allocation and transactional fail-closed atomicity.

#![forbid(unsafe_code)]

pub mod capabilities;
pub mod clip;
pub mod error;
pub mod quantize;
pub mod timeline;
pub mod transport;

pub use clip::{
    split_clip_bounds, AudioClip, AutomationClip, AutomationPoint, ClipInstance, ClipSource,
    ClipSourceKind, MidiClip, NoteEvent,
};
pub use error::{
    canonicalize_float, validate_block_frames, validate_finite_range, validate_positive_finite,
    validate_ppqn, validate_sample_rate, validate_sample_rate_u32, validate_tempo_bpm,
    validate_tempo_bpm_x100, TimelineError, MAX_BLOCK_FRAMES, MAX_CLIPS, MAX_CLIP_GAIN,
    MAX_EVENTS_PER_CLIP, MAX_GRID_TICKS, MAX_PITCH_BEND_CENTS, MAX_PPQN, MAX_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_U32, MAX_STRENGTH_MILLI, MAX_SWING, MAX_SWING_MILLI, MAX_TALA_MATRAS,
    MAX_TALA_VIBHAGS, MAX_TEMPO_BPM, MAX_TEMPO_BPM_X100, MAX_TEMPO_POINTS, MAX_TIME_SIG_NUM,
    MAX_TRACKS, MAX_TRACK_NAME_LEN, MIN_PPQN, MIN_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_U32,
    MIN_TEMPO_BPM, MIN_TEMPO_BPM_X100, SUBNORMAL_THRESHOLD,
};
pub use quantize::{
    grid_ticks_checked, quantize_midi_clip, quantize_tick, quantize_tick_swung_checked,
    GridDivision, GridModifier, QuantizeConfig,
};
pub use timeline::{
    PlacementPolicy, ScheduledEvent, ScheduledEventKind, Timeline, Track, TrackKind,
};
pub use transport::{
    tala_position_at_tick, tick_to_bar_beat_tick, ticks_to_sample_count, BarBeatTick, SampleCount,
    TalaGrid, TalaPosition, TalaPreset, TalaStep, TalaVibhag, TempoCurve, TempoMap, TempoPoint,
    TimeSignature, Transport, TransportState, VibhagMarker,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_destructive_split_trim_slip_and_loop_preserve_source() {
        let mut tl = Timeline::new(480, 48_000.0, 120.0).unwrap();
        let track = tl
            .add_track("Lead", TrackKind::Midi, PlacementPolicy::NonOverlapping)
            .unwrap();
        let note = NoteEvent::new(0, 240, 0, 60, 100, 0.0, 0.5, 0.25).unwrap();
        let note2 = NoteEvent::new(480, 240, 0, 64, 96, 12.5, 0.75, 0.5).unwrap();
        let src = ClipSourceKind::Midi(MidiClip::new(960, vec![note, note2]).unwrap());
        let src_id = tl.register_source(src.clone()).unwrap();

        let clip_id = tl.place_clip(track, src_id, 480, 960, 0, 1.0).unwrap();
        let (left_id, right_id) = tl.split_clip(track, clip_id, 960).unwrap();
        assert_eq!(left_id, clip_id);
        assert_ne!(right_id, clip_id);

        tl.trim_clip(track, right_id, 1080, 240).unwrap();
        tl.slip_clip(track, left_id, 120).unwrap();
        tl.set_clip_loop(track, left_id, true, 0, 480).unwrap();

        // Source buffer remains completely unmutated.
        assert_eq!(tl.get_source(src_id).unwrap().kind, src);
    }

    #[test]
    fn schedule_block_emits_notes_across_loop_wrap_without_alloc() {
        let mut tl = Timeline::new(480, 48_000.0, 120.0).unwrap();
        let track = tl
            .add_track("Piano", TrackKind::Midi, PlacementPolicy::NonOverlapping)
            .unwrap();
        let n1 = NoteEvent::new(0, 120, 0, 60, 100, 0.0, 0.0, 0.0).unwrap();
        let src_id = tl
            .register_source(ClipSourceKind::Midi(MidiClip::new(480, vec![n1]).unwrap()))
            .unwrap();
        tl.place_clip(track, src_id, 0, 480, 0, 1.0).unwrap();
        tl.transport.set_loop_region(0, 480).unwrap();
        tl.transport.set_loop_enabled(true).unwrap();
        tl.transport.set_state(TransportState::Playing);

        // At 120 BPM, 480 PPQN, 48000 Hz: 480 ticks = 24000 samples.
        // Schedule 24050 samples -> wraps at sample 24000 and re-triggers tick 0!
        let mut out = [ScheduledEvent {
            sample_offset: 0,
            track_id: 0,
            clip_id: 0,
            tick: 0,
            kind: ScheduledEventKind::NoteOff {
                channel: 0,
                note: 0,
            },
        }; 64];

        let count = tl.schedule_block(24_050, &mut out).unwrap();
        assert!(count >= 4, "expected NoteOn, NoteOff, LoopWrap, NoteOn; got {count}");
        assert!(matches!(
            out[0].kind,
            ScheduledEventKind::NoteOn { note: 60, .. }
        ));
        assert_eq!(out[0].sample_offset, 0);
        assert!(out[..count]
            .iter()
            .any(|e| matches!(e.kind, ScheduledEventKind::LoopWrap { from_tick: 480, to_tick: 0 }) && e.sample_offset == 24_000));
        assert!(out[..count]
            .iter()
            .any(|e| e.sample_offset == 24_000 && matches!(e.kind, ScheduledEventKind::NoteOn { note: 60, .. })));
    }

    #[test]
    fn tala_presets_and_markers_accurate() {
        let teental = TalaGrid::from_preset(TalaPreset::Teental, 480).unwrap();
        let sam = teental.position_at_tick(0).unwrap();
        assert!(sam.is_sam && sam.marker == VibhagMarker::Sam && sam.matra == 1);
        let khali = teental.position_at_tick(8 * 480).unwrap();
        assert_eq!(khali.matra, 9);
        assert_eq!(khali.marker, VibhagMarker::Khali);
        assert!(khali.is_vibhag_start);

        let rupak = TalaGrid::from_preset(TalaPreset::Rupak, 480).unwrap();
        assert_eq!(rupak.total_matras(), 7);
        assert_eq!(rupak.position_at_tick(0).unwrap().marker, VibhagMarker::Khali);

        let jhaptaal = TalaGrid::from_preset(TalaPreset::Jhaptaal, 480).unwrap();
        assert_eq!(jhaptaal.total_matras(), 10);
        assert_eq!(jhaptaal.position_at_tick(5 * 480).unwrap().marker, VibhagMarker::Khali);

        let adi = TalaGrid::from_preset(TalaPreset::Adi, 480).unwrap();
        assert_eq!(adi.total_matras(), 8);
    }

    #[test]
    fn quantize_with_swing_is_monotone_and_idempotent() {
        let cfg = QuantizeConfig::new(GridDivision::Sixteenth, GridModifier::Straight, 1.0, 0.5)
            .unwrap();
        let mut prev = 0u64;
        for t in 0..=960u64 {
            let q1 = quantize_tick(t, 480, &cfg).unwrap();
            let q2 = quantize_tick(q1, 480, &cfg).unwrap();
            assert_eq!(q1, q2, "quantize not idempotent at t={t}");
            assert!(q1 >= prev, "quantize not monotone at t={t}: {q1} < {prev}");
            prev = q1;
        }
    }
}
