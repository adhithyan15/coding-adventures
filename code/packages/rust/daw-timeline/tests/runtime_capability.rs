//! VER08b runtime capability conformance for `daw-timeline`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time: the full public API is
//! exercised inside a process sandboxed to the minimal armed baseline.
//!
//! On non-Linux hosts (including Windows) the gate reports `NOT-LIVE` (RCG010);
//! set `RCG_STRICT=1` on Linux to turn not-live into failure.

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use daw_timeline::{
    quantize_midi_clip, quantize_tick, quantize_tick_swung_checked, split_clip_bounds,
    tala_position_at_tick, tick_to_bar_beat_tick, ticks_to_sample_count, AudioClip,
    AutomationClip, AutomationPoint, ClipSourceKind, GridDivision, GridModifier, MidiClip,
    NoteEvent, PlacementPolicy, QuantizeConfig, ScheduledEvent, ScheduledEventKind, TalaGrid,
    TalaPreset, TempoCurve, TempoMap, TempoPoint, TimeSignature, Timeline, TrackKind,
    TransportState,
};
use std::path::PathBuf;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let note1 = NoteEvent::new(0, 120, 0, 60, 100, 0.0, 0.5, 0.25).unwrap();
    let note2 = NoteEvent::new(240, 120, 0, 64, 96, -25.0, 0.75, 0.5).unwrap();
    let midi_clip = MidiClip::new(480, vec![note1, note2]).unwrap();
    let audio_clip = AudioClip::new(960, 48_000, 48_000.0, 2).unwrap();
    let auto_clip = AutomationClip::new(
        480,
        vec![
            AutomationPoint::new(0, 0.0).unwrap(),
            AutomationPoint::new(240, 0.8).unwrap(),
        ],
    )
    .unwrap();
    let q_cfg = QuantizeConfig::new(GridDivision::Sixteenth, GridModifier::Straight, 1.0, 0.5)
        .unwrap();
    let tala = TalaGrid::from_preset(TalaPreset::Teental, 480).unwrap();
    let sig = TimeSignature::new(4, 4).unwrap();
    let tempo_map = TempoMap::from_points(vec![
        TempoPoint::new(0, 120.0, TempoCurve::LinearRamp).unwrap(),
        TempoPoint::new(480, 140.0, TempoCurve::Constant).unwrap(),
    ])
    .unwrap();

    let mut tl = Timeline::new(480, 48_000.0, 120.0).unwrap();
    tl.transport.set_time_signature(sig).unwrap();
    tl.transport.set_tempo_map(tempo_map).unwrap();
    tl.transport.set_tala(tala.clone()).unwrap();
    tl.transport.set_loop_region(0, 480).unwrap();
    tl.transport.set_loop_enabled(true).unwrap();

    let m_track = tl
        .add_track("MIDI", TrackKind::Midi, PlacementPolicy::NonOverlapping)
        .unwrap();
    let a_track = tl
        .add_track("Audio", TrackKind::Audio, PlacementPolicy::NonOverlapping)
        .unwrap();
    let au_track = tl
        .add_track("Auto", TrackKind::Automation, PlacementPolicy::Layered)
        .unwrap();

    let m_src = tl.register_source(ClipSourceKind::Midi(midi_clip.clone())).unwrap();
    let a_src = tl.register_source(ClipSourceKind::Audio(audio_clip)).unwrap();
    let au_src = tl.register_source(ClipSourceKind::Automation(auto_clip)).unwrap();

    let m_clip_id = tl.place_clip(m_track, m_src, 0, 480, 0, 1.0).unwrap();
    let _ = tl.place_clip(a_track, a_src, 0, 960, 0, 0.9).unwrap();
    let _ = tl.place_clip(au_track, au_src, 0, 480, 0, 1.0).unwrap();

    let scratch = vec![
        ScheduledEvent {
            sample_offset: 0,
            track_id: 0,
            clip_id: 0,
            tick: 0,
            kind: ScheduledEventKind::NoteOff {
                channel: 0,
                note: 0,
            },
        };
        256
    ];

    Box::new(move || {
        let mut checks = Vec::new();

        checks.push(check(
            "ticks_to_sample_count valid & hostile",
            ticks_to_sample_count(480, 480, 12_000, 48_000)
                .map(|s| s.samples == 24_000)
                .unwrap_or(false)
                && ticks_to_sample_count(480, 0, 12_000, 48_000).is_err(),
        ));

        checks.push(check(
            "tick_to_bar_beat_tick & tala_position_at_tick",
            tick_to_bar_beat_tick(2_880, 480, 4, 4)
                .map(|b| b.bar == 2 && b.beat == 3 && b.tick == 0)
                .unwrap_or(false)
                && tala_position_at_tick(3_840, 480, 16)
                    .map(|t| t.avartan == 1 && t.matra == 9)
                    .unwrap_or(false)
                && tala.position_at_tick(0).map(|p| p.is_sam).unwrap_or(false),
        ));

        checks.push(check(
            "quantize & split_clip_bounds",
            quantize_tick_swung_checked(170, 120, 1_000, 500) == Ok((180, 1))
                && quantize_tick(130, 480, &q_cfg).is_ok()
                && quantize_midi_clip(&midi_clip, 480, &q_cfg).is_ok()
                && split_clip_bounds(480, 960, 120, 720) == Ok((240, 360)),
        ));

        let mut tl_local = tl.clone();
        let mut buf = scratch.clone();
        tl_local.transport.set_state(TransportState::Playing);
        let split_ok = tl_local.split_clip(m_track, m_clip_id, 240).is_ok();
        let sched_ok = tl_local
            .schedule_block(24_050, &mut buf)
            .map(|n| n > 0)
            .unwrap_or(false);
        checks.push(check("timeline split + schedule_block", split_ok && sched_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/daw-timeline",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
