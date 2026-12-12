"""Unit and Warrant parity tests for daw_timeline (DAW04)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_timeline import (
    MAX_CLIPS,
    MAX_TEMPO_POINTS,
    U64_MAX,
    AudioClip,
    AutomationClip,
    AutomationPoint,
    BarBeatTick,
    ClipInstance,
    ClipSourceKind,
    GridDivision,
    GridModifier,
    MidiClip,
    NoteEvent,
    PlacementPolicy,
    QuantizeConfig,
    SampleCount,
    ScheduledEvent,
    ScheduledEventKind,
    TalaGrid,
    TalaPreset,
    TalaStep,
    TempoCurve,
    TempoMap,
    TempoPoint,
    Timeline,
    TimelineError,
    TimelineErrorKind,
    TimeSignature,
    TrackKind,
    TransportState,
    VibhagMarker,
    grid_ticks_checked,
    quantize_midi_clip,
    quantize_tick,
    quantize_tick_swung_checked,
    split_clip_bounds,
    tala_position_at_tick,
    tick_to_bar_beat_tick,
    ticks_to_sample_count,
)


def test_warrant_known_examples() -> None:
    assert ticks_to_sample_count(480, 480, 12_000, 48_000) == SampleCount(24_000)
    for bad_args in (
        (480, 0, 12_000, 48_000),
        (480, 480, 1_999, 48_000),
        (480, 480, 40_001, 48_000),
        (480, 480, 12_000, 7_999),
    ):
        with raises(TimelineError) as exc:
            ticks_to_sample_count(*bad_args)
        assert exc.value.kind == TimelineErrorKind.INVALID_PARAMETER

    with raises(TimelineError) as exc:
        ticks_to_sample_count(U64_MAX, 1, 2_000, 384_000)
    assert exc.value.kind == TimelineErrorKind.ARITHMETIC_OVERFLOW

    assert tick_to_bar_beat_tick(0, 480, 4, 4) == BarBeatTick(1, 1, 0)
    assert tick_to_bar_beat_tick(2_880, 480, 4, 4) == BarBeatTick(2, 3, 0)
    assert tick_to_bar_beat_tick(1_680, 480, 7, 8) == BarBeatTick(2, 1, 0)

    assert tala_position_at_tick(0, 480, 16) == TalaStep(1, 1, 0)
    assert tala_position_at_tick(3_840, 480, 16) == TalaStep(1, 9, 0)
    assert tala_position_at_tick(4_800, 480, 10) == TalaStep(2, 1, 0)

    assert quantize_tick_swung_checked(130, 120, 1_000, 0) == (120, 1)
    assert quantize_tick_swung_checked(170, 120, 1_000, 500) == (180, 1)
    assert quantize_tick_swung_checked(140, 120, 500, 0) == (130, 1)

    assert split_clip_bounds(480, 960, 120, 720) == (240, 360)
    for bad in ((480, 960, 0, 480), (480, 960, 0, 1_440), (480, 0, 0, 500)):
        with raises(TimelineError) as exc:
            split_clip_bounds(*bad)
        assert exc.value.kind == TimelineErrorKind.INVALID_PARAMETER


def test_non_destructive_split_trim_slip_and_loop_preserve_source() -> None:
    tl = Timeline.new(480, 48_000.0, 120.0)
    track = tl.add_track("Lead", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    note = NoteEvent.new(0, 240, 0, 60, 100, 0.0, 0.5, 0.25)
    note2 = NoteEvent.new(480, 240, 0, 64, 96, 12.5, 0.75, 0.5)
    src = ClipSourceKind.Midi(MidiClip.new(960, [note, note2]))
    src_id = tl.register_source(src)

    clip_id = tl.place_clip(track, src_id, 480, 960, 0, 1.0)
    left_id, right_id = tl.split_clip(track, clip_id, 960)
    assert left_id == clip_id
    assert right_id != clip_id

    tl.trim_clip(track, right_id, 1_080, 240)
    tl.slip_clip(track, left_id, 120)
    tl.set_clip_loop(track, left_id, True, 0, 480)

    got = tl.get_source(src_id)
    assert got is not None and got.kind == src


def test_schedule_block_emits_notes_across_loop_wrap() -> None:
    tl = Timeline.new(480, 48_000.0, 120.0)
    track = tl.add_track("Piano", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    n1 = NoteEvent.new(0, 120, 0, 60, 100)
    src_id = tl.register_source(ClipSourceKind.Midi(MidiClip.new(480, [n1])))
    tl.place_clip(track, src_id, 0, 480, 0, 1.0)
    tl.transport.set_loop_region(0, 480)
    tl.transport.set_loop_enabled(True)
    tl.transport.set_state(TransportState.Playing)

    out = [ScheduledEvent.default() for _ in range(64)]
    count = tl.schedule_block(24_050, out)
    assert count >= 4
    assert isinstance(out[0].kind, ScheduledEventKind.NoteOn)
    assert out[0].kind.note == 60
    assert out[0].sample_offset == 0
    assert any(
        isinstance(e.kind, ScheduledEventKind.LoopWrap)
        and e.kind.from_tick == 480
        and e.kind.to_tick == 0
        and e.sample_offset == 24_000
        for e in out[:count]
    )
    assert any(
        e.sample_offset == 24_000 and isinstance(e.kind, ScheduledEventKind.NoteOn)
        for e in out[:count]
    )


def test_tala_presets_and_markers_accurate() -> None:
    teental = TalaGrid.from_preset(TalaPreset.Teental, 480)
    sam = teental.position_at_tick(0)
    assert sam.is_sam and sam.marker == VibhagMarker.Sam and sam.matra == 1
    khali = teental.position_at_tick(8 * 480)
    assert khali.matra == 9
    assert khali.marker == VibhagMarker.Khali
    assert khali.is_vibhag_start

    rupak = TalaGrid.from_preset(TalaPreset.Rupak, 480)
    assert rupak.total_matras() == 7
    assert rupak.position_at_tick(0).marker == VibhagMarker.Khali

    jhaptaal = TalaGrid.from_preset(TalaPreset.Jhaptaal, 480)
    assert jhaptaal.total_matras() == 10
    assert jhaptaal.position_at_tick(5 * 480).marker == VibhagMarker.Khali

    adi = TalaGrid.from_preset(TalaPreset.Adi, 480)
    assert adi.total_matras() == 8


def test_quantize_with_swing_monotone_idempotent_and_clip() -> None:
    cfg = QuantizeConfig.new(GridDivision.Sixteenth, GridModifier.Straight, 1.0, 0.5)
    prev = 0
    for t in range(961):
        q1 = quantize_tick(t, 480, cfg)
        q2 = quantize_tick(q1, 480, cfg)
        assert q1 == q2
        assert q1 >= prev
        prev = q1

    # All divisions & modifiers
    for div in (
        GridDivision.Whole,
        GridDivision.Half,
        GridDivision.Quarter,
        GridDivision.Eighth,
        GridDivision.Sixteenth,
        GridDivision.ThirtySecond,
        GridDivision.SixtyFourth,
    ):
        for mod in (GridModifier.Straight, GridModifier.Triplet, GridModifier.Dotted):
            assert grid_ticks_checked(960, div, mod) >= 1

    # quantize_midi_clip success + preserves original clip
    clip = MidiClip.new(
        480,
        [NoteEvent.new(15, 60, 0, 60, 90), NoteEvent.new(450, 30, 0, 62, 95)],
    )
    q_clip = quantize_midi_clip(
        clip,
        480,
        QuantizeConfig.new(GridDivision.Quarter, GridModifier.Straight, 1.0, 0.0),
    )
    assert q_clip.events()[0].start_tick == 0
    assert q_clip.events()[1].start_tick == 480
    assert q_clip.length_ticks() == 510
    assert clip.events()[0].start_tick == 15


def test_tracks_solo_mute_and_clip_types() -> None:
    tl = Timeline.new(480, 48_000.0, 120.0)
    t_aud = tl.add_track("Audio", TrackKind.Audio, PlacementPolicy.Layered)
    t_inst = tl.add_track("Inst", TrackKind.Instrument, PlacementPolicy.NonOverlapping)
    t_auto = tl.add_track("Auto", TrackKind.Automation, PlacementPolicy.NonOverlapping)

    midi_clip = MidiClip.new(480, [NoteEvent.new(0, 120, 0, 60, 100)])
    midi_clip.add_note(NoteEvent.new(240, 120, 0, 60, 100))
    assert len(midi_clip.events()) == 2

    audio_clip = AudioClip.new(480, 24_000, 48_000.0, 2)
    assert audio_clip.sample_rate_hz() == 48_000.0
    assert audio_clip.channels() == 2

    auto_clip = AutomationClip.new(
        480, [AutomationPoint.new(0, 0.25), AutomationPoint.new(240, 0.75)]
    )
    assert len(auto_clip.points()) == 2

    s_midi = tl.register_source(ClipSourceKind.Midi(midi_clip))
    s_aud = tl.register_source(ClipSourceKind.Audio(audio_clip))
    s_auto = tl.register_source(ClipSourceKind.Automation(auto_clip))

    # Mismatched track kind fails
    with raises(TimelineError):
        tl.place_clip(t_aud, s_midi, 0, 480, 0, 1.0)
    with raises(TimelineError):
        tl.place_clip(t_inst, s_aud, 0, 480, 0, 1.0)
    with raises(TimelineError):
        tl.place_clip(t_auto, s_midi, 0, 480, 0, 1.0)

    # Layered audio placement allows overlap
    c_a1 = tl.place_clip(t_aud, s_aud, 0, 480, 0, 1.0)
    tl.place_clip(t_aud, s_aud, 120, 480, 0, 0.5)
    tl.place_clip(t_inst, s_midi, 0, 480, 0, 1.0)
    c_auto = tl.place_clip(t_auto, s_auto, 0, 960, 0, 1.0)

    # Solo-in-place & mute
    assert tl.is_track_audible(t_aud)
    tl.set_track_mute(t_aud, True)
    assert not tl.is_track_audible(t_aud)
    tl.set_track_mute(t_aud, False)
    tl.set_track_solo(t_inst, True)
    assert tl.is_track_audible(t_inst)
    assert not tl.is_track_audible(t_aud)
    tl.set_track_solo(t_inst, False)

    # Loop automation & audio & midi clips
    tl.set_clip_loop(t_auto, c_auto, True, 0, 480)
    tl.set_clip_loop(t_aud, c_a1, True, 0, 240)

    # Set looped MIDI clip on a new track
    t_loop_m = tl.add_track("LoopMidi", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    s_loop_m = tl.register_source(
        ClipSourceKind.Midi(MidiClip.new(240, [NoteEvent.new(0, 240, 0, 62, 100)]))
    )
    c_lm = tl.place_clip(t_loop_m, s_loop_m, 0, 480, 0, 1.0)
    tl.set_clip_loop(t_loop_m, c_lm, True, 0, 240)

    tl.set_emit_tala_markers(True)
    tl.transport.set_tala(TalaGrid.from_preset(TalaPreset.Keherwa, 240))
    tl.transport.set_time_signature(TimeSignature.new(4, 4))
    assert tl.transport.current_bar_beat_tick() == BarBeatTick(1, 1, 0)
    assert tl.transport.current_tala_position().is_sam

    # Stopped transport emits 0 events
    assert tl.schedule_block(64) == []
    tl.transport.set_state(TransportState.Paused)
    assert tl.schedule_block(64) == []

    tl.transport.set_state(TransportState.Recording)
    evs = tl.advance_block(24_000)
    assert any(isinstance(e.kind, ScheduledEventKind.AutomationValue) for e in evs)
    assert any(isinstance(e.kind, ScheduledEventKind.AudioSlice) for e in evs)
    assert any(isinstance(e.kind, ScheduledEventKind.TalaMarker) for e in evs)
    assert any(
        isinstance(e.kind, ScheduledEventKind.NoteOff) and e.kind.note == 62
        for e in evs
    )

    tl.transport.set_state(TransportState.Stopped)
    assert tl.transport.position_ticks() == 0
    assert tl.transport.position_samples() == 0


def test_tempo_map_and_clip_instance_edge_cases() -> None:
    tm = TempoMap.from_points(
        [
            TempoPoint.new(0, 120.0, TempoCurve.LinearRamp),
            TempoPoint.new(480, 120.0 + 1.0e-8, TempoCurve.Constant),
        ]
    )
    # Near-constant ramp uses midpoint approximation branch
    secs = tm.tick_to_seconds(480, 480)
    assert math.isclose(secs, 0.5, rel_tol=1e-6)
    assert math.isclose(tm.tempo_at_tick(240), 120.0, rel_tol=1e-6)

    # Update existing point at tick 480 and insert a new point
    tm.set_point(TempoPoint.new(480, 140.0, TempoCurve.Constant))
    tm.set_point(TempoPoint.new(960, 160.0, TempoCurve.Constant))
    assert len(tm.points()) == 3
    assert tm.tempo_at_tick(960) == 160.0

    # ClipInstance mapping before/inside/after & looped
    ci = ClipInstance(
        clip_id=1,
        source_id=1,
        timeline_start_tick=100,
        timeline_duration_ticks=300,
        source_offset_ticks=10,
        loop_enabled=True,
        loop_start_tick=50,
        loop_length_ticks=100,
        gain=1.0,
        muted=False,
    )
    assert ci.map_timeline_tick_to_source(50, 200) is None
    assert ci.map_timeline_tick_to_source(100, 200) == 10  # before loop_start_tick
    assert ci.map_timeline_tick_to_source(250, 200) == 60  # (160 - 50) % 100 + 50

    ci_noloop = ClipInstance(1, 1, 0, 500, 0, False, 0, 100, 1.0, False)
    assert ci_noloop.map_timeline_tick_to_source(250, 200) is None

    # NotFound & TimelineError formatting/equality
    tl = Timeline.new(480, 48_000.0, 120.0)
    with raises(TimelineError) as exc:
        tl.is_track_audible(999)
    assert exc.value.kind == TimelineErrorKind.NOT_FOUND
    assert "999" in str(exc.value)
    assert exc.value == TimelineError.not_found("track", 999)
    assert len(tl.sources()) == 0
    assert MAX_CLIPS == 8_192 and MAX_TEMPO_POINTS == 65_536


def test_loop_full_wraps_non_looped_automation_and_equalities() -> None:
    # Exercise crosses + full_wraps > 0 + boundary start wrap
    # At ppqn=32767, sr=8000, bpm=400: ~27.3 ticks/frame
    tl = Timeline.new(32_767, 8_000.0, 400.0)
    tm = tl.add_track("M", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    ta = tl.add_track("A", TrackKind.Automation, PlacementPolicy.NonOverlapping)
    tau = tl.add_track("Aud", TrackKind.Audio, PlacementPolicy.NonOverlapping)

    sm = tl.register_source(
        ClipSourceKind.Midi(MidiClip.new(10, [NoteEvent.new(0, 10, 0, 60, 100)]))
    )
    sa = tl.register_source(
        ClipSourceKind.Automation(
            AutomationClip.new(10, [AutomationPoint.new(2, 0.5)])
        )
    )
    sau = tl.register_source(
        ClipSourceKind.Audio(AudioClip.new(10, 48_000, 48_000.0, 1))
    )
    tl.place_clip(tm, sm, 0, 10, 0, 1.0)
    tl.place_clip(ta, sa, 0, 10, 0, 1.0)
    tl.place_clip(tau, sau, 0, 10, 0, 1.0)

    tl.transport.set_loop_region(0, 10)
    tl.transport.set_loop_enabled(True)
    tl.transport.set_state(TransportState.Playing)
    evs = tl.schedule_block(4)
    wraps = [e for e in evs if isinstance(e.kind, ScheduledEventKind.LoopWrap)]
    assert len(wraps) >= 3
    assert any(
        isinstance(e.kind, ScheduledEventKind.AutomationValue) for e in evs
    )

    # Start past loop_end to trigger frame-0 boundary wrap
    tl.transport.locate_tick(15)
    evs2 = tl.schedule_block(1)
    assert any(isinstance(e.kind, ScheduledEventKind.LoopWrap) for e in evs2)

    # Non-looped automation without transport loop + looped midi clip end note-off
    tl2 = Timeline.new(480, 48_000.0, 120.0)
    t_auto = tl2.add_track("Auto", TrackKind.Automation, PlacementPolicy.NonOverlapping)
    t_midi = tl2.add_track("Midi", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    s_auto = tl2.register_source(
        ClipSourceKind.Automation(
            AutomationClip.new(480, [AutomationPoint.new(10, 0.8)])
        )
    )
    s_midi = tl2.register_source(
        ClipSourceKind.Midi(MidiClip.new(240, [NoteEvent.new(0, 240, 0, 64, 100)]))
    )
    tl2.place_clip(t_auto, s_auto, 0, 480, 0, 1.0)
    cm = tl2.place_clip(t_midi, s_midi, 0, 300, 0, 1.0)
    tl2.set_clip_loop(t_midi, cm, True, 0, 240)
    tl2.transport.set_state(TransportState.Playing)
    evs3 = tl2.schedule_block(24_000)
    assert any(
        isinstance(e.kind, ScheduledEventKind.AutomationValue) and e.kind.value == 0.8
        for e in evs3
    )
    assert any(
        isinstance(e.kind, ScheduledEventKind.NoteOff) and e.tick == 300
        for e in evs3
    )

    # Equality & repr checks
    tl_copy = tl2.clone()
    assert tl_copy == tl2
    assert tl_copy.tracks()[0] == tl2.tracks()[0]
    assert tl_copy.transport == tl2.transport
    assert repr(MidiClip.new(10, [])) and repr(AudioClip.new(10, 10, 48_000.0, 1))
    assert repr(AutomationClip.new(10, []))

    # Error checks for type guards and NotFound
    with raises(TimelineError):
        tl2.set_track_mute(999, True)
    with raises(TimelineError):
        tl2.set_track_solo(999, True)
    with raises(TimelineError):
        tl2.split_clip(t_midi, 999, 100)
    with raises(TimelineError):
        tl2.trim_clip(t_midi, 999, 0, 100)
    with raises(TimelineError):
        tl2.slip_clip(t_midi, 999, 10)
    with raises(TimelineError):
        tl2.set_clip_loop(t_midi, 999, False, 0, 0)
    with raises(TimelineError):
        tl2.place_clip(t_midi, 999, 0, 10, 0, 1.0)
    with raises(TimelineError):
        tl2.schedule_block(1, "not_a_list")  # type: ignore[arg-type]


def test_looped_midi_wrap_note_offs_and_validation_branches() -> None:
    # Looped MIDI clip crossing transport loop_end triggers looped NoteOffs
    tl = Timeline.new(480, 48_000.0, 120.0)
    t_muted = tl.add_track("Muted", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    tl.set_track_mute(t_muted, True)
    t_m = tl.add_track("Midi", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    sm = tl.register_source(
        ClipSourceKind.Midi(
            MidiClip.new(240, [NoteEvent.new(0, 240, 0, 60, 100)])
        )
    )
    tl.place_clip(t_muted, sm, 0, 480, 0, 1.0)
    cm = tl.place_clip(t_m, sm, 0, 480, 0, 1.0)
    tl.set_clip_loop(t_m, cm, True, 0, 240)
    tl.transport.set_loop_region(0, 400)
    tl.transport.set_loop_enabled(True)
    tl.transport.set_state(TransportState.Playing)
    evs = tl.schedule_block(21_000)
    assert any(
        isinstance(e.kind, ScheduledEventKind.NoteOff) and e.tick == 400
        for e in evs
    )

    # Looped trim_clip advancing past loop_start_tick
    tl.trim_clip(t_m, cm, 300, 180)
    assert tl.tracks()[1].clips()[0].source_offset_ticks == 60

    # Non-equality branches & type/domain validation guards
    mc = MidiClip.new(100, [NoteEvent.new(0, 10, 0, 60, 100)])
    ac = AudioClip.new(100, 100, 48_000.0, 2)
    auc = AutomationClip.new(100, [AutomationPoint.new(0, 0.5)])
    assert mc != "x" and ac != "x" and auc != "x"
    assert tl.tracks()[0] != "x" and tl != "x"
    assert tl.transport != "x" and tl.transport.tempo_map() != "x"
    assert tl.transport.tala() != "x"
    assert TimelineError.overlap("x") != "x"

    # Non-looped trim start advancing past source clip length must fail
    tl.set_clip_loop(t_m, cm, False, 0, 240)
    with raises(TimelineError):
        tl.trim_clip(t_m, cm, 999, 10)
    tl.set_clip_loop(t_m, cm, True, 0, 240)

    q_cfg = QuantizeConfig.new(GridDivision.Quarter, GridModifier.Straight, 1.0, 0.0)
    ci_zero_loop = ClipInstance(1, 1, 0, 10, 0, True, 0, 0, 1.0, False)
    ci_over_loop = ClipInstance(1, 1, 0, 10, 0, True, 5, 10, 1.0, False)
    tp0 = TempoPoint.new(0, 120.0, TempoCurve.Constant)
    tp1 = TempoPoint.new(0, 130.0, TempoCurve.Constant)

    for bad_call in (
        lambda: mc.add_note("bad"),  # type: ignore[arg-type]
        lambda: mc.add_note(NoteEvent.new(95, 10, 0, 61, 100)),
        lambda: MidiClip.new(100, "bad"),  # type: ignore[arg-type]
        lambda: MidiClip.new(100, [NoteEvent.new(95, 10, 0, 60, 100)]),
        lambda: AutomationClip.new(100, "bad"),  # type: ignore[arg-type]
        lambda: AutomationClip.new(100, ["bad"]),  # type: ignore[list-item]
        lambda: AutomationClip.new(100, [AutomationPoint.new(100, 0.5)]),
        lambda: ClipSourceKind("Unknown", mc),
        lambda: ClipSourceKind("Midi", ac),
        lambda: ClipSourceKind("Audio", mc),
        lambda: ClipSourceKind("Automation", mc),
        lambda: ClipInstance(1, 1, 0, 10, 0, "no", 0, 10, 1.0, False),  # type: ignore[arg-type]
        lambda: ClipInstance(1, 1, 0, 10, 0, False, 0, 10, 1.0, "no"),  # type: ignore[arg-type]
        lambda: ci_zero_loop.map_timeline_tick_to_source(0, 10),
        lambda: ci_over_loop.map_timeline_tick_to_source(0, 10),
        lambda: QuantizeConfig.new("bad", GridModifier.Straight, 1.0, 0.0),  # type: ignore[arg-type]
        lambda: QuantizeConfig.new(GridDivision.Quarter, "bad", 1.0, 0.0),  # type: ignore[arg-type]
        lambda: grid_ticks_checked(480, "bad", GridModifier.Straight),  # type: ignore[arg-type]
        lambda: grid_ticks_checked(480, GridDivision.Quarter, "bad"),  # type: ignore[arg-type]
        lambda: quantize_tick(0, 480, "bad"),  # type: ignore[arg-type]
        lambda: quantize_midi_clip("bad", 480, q_cfg),  # type: ignore[arg-type]
        lambda: quantize_midi_clip(mc, 480, "bad"),  # type: ignore[arg-type]
        lambda: TalaGrid.from_preset("bad", 480),  # type: ignore[arg-type]
        lambda: TalaGrid.custom(480, "bad"),  # type: ignore[arg-type]
        lambda: TalaGrid.custom(480, [("bad",)]),  # type: ignore[list-item]
        lambda: TalaGrid.custom(480, [(4, "bad")]),  # type: ignore[list-item]
        lambda: TalaGrid.custom(480, [(1, VibhagMarker.Sam)] * 33),
        lambda: TalaGrid.custom(480, [(16, VibhagMarker.Sam)] * 9),
        lambda: TempoPoint.new(0, 120.0, "bad"),  # type: ignore[arg-type]
        lambda: TempoMap.from_points("bad"),  # type: ignore[arg-type]
        lambda: TempoMap.from_points(["bad"]),  # type: ignore[list-item]
        lambda: TempoMap.from_points([tp0, tp1]),
        lambda: tl.transport.tempo_map().set_point("bad"),  # type: ignore[arg-type]
        lambda: tl.transport.set_state("bad"),  # type: ignore[arg-type]
        lambda: tl.transport.set_loop_enabled("bad"),  # type: ignore[arg-type]
        lambda: tl.transport.set_time_signature("bad"),  # type: ignore[arg-type]
        lambda: tl.transport.set_tempo_map("bad"),  # type: ignore[arg-type]
        lambda: tl.transport.set_tala("bad"),  # type: ignore[arg-type]
        lambda: tl.set_emit_tala_markers("bad"),  # type: ignore[arg-type]
        lambda: tl.add_track(123, TrackKind.Midi, PlacementPolicy.Layered),  # type: ignore[arg-type]
        lambda: tl.add_track("X", "bad", PlacementPolicy.Layered),  # type: ignore[arg-type]
        lambda: tl.add_track("X", TrackKind.Midi, "bad"),  # type: ignore[arg-type]
        lambda: tl.set_track_mute(t_m, "bad"),  # type: ignore[arg-type]
        lambda: tl.set_track_solo(t_m, "bad"),  # type: ignore[arg-type]
        lambda: tl.register_source("bad"),  # type: ignore[arg-type]
        lambda: tl.place_clip(t_m, sm, 0, 0, 0, 1.0),
        lambda: tl.place_clip(t_m, sm, 0, 10, 999, 1.0),
        lambda: tl.trim_clip(t_m, cm, 0, 0),
        lambda: tl.set_clip_loop(t_m, cm, "bad", 0, 10),  # type: ignore[arg-type]
        lambda: tl.set_clip_loop(t_m, cm, True, 0, 0),
    ):
        with raises(TimelineError):
            bad_call()

def register_tests(suite: Suite) -> None:
    """Register all timeline_unit tests into ``suite``."""
    register_module_tests(suite, "timeline_unit", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
