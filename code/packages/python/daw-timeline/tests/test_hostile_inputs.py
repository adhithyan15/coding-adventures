"""Zero-CVE hostile-input test suite for daw_timeline (DAW04)."""

from __future__ import annotations

import math
import time

import pytest

from daw_timeline import (
    I64_MAX,
    I64_MIN,
    MAX_BLOCK_FRAMES,
    MAX_CLIPS,
    MAX_EVENTS_PER_CLIP,
    MAX_GRID_TICKS,
    MAX_SCHEDULED_EVENTS,
    MAX_TEMPO_POINTS,
    MAX_TRACKS,
    SUBNORMAL_THRESHOLD,
    U8_MAX,
    U16_MAX,
    U32_MAX,
    U64_MAX,
    AudioClip,
    AutomationClip,
    AutomationPoint,
    ClipSourceKind,
    GridDivision,
    GridModifier,
    MidiClip,
    NoteEvent,
    PlacementPolicy,
    QuantizeConfig,
    ScheduledEvent,
    ScheduledEventKind,
    TalaGrid,
    TempoCurve,
    TempoMap,
    TempoPoint,
    Timeline,
    TimelineError,
    TimelineErrorKind,
    TimeSignature,
    TrackKind,
    Transport,
    TransportState,
    VibhagMarker,
    canonicalize_float,
    grid_ticks_checked,
    quantize_midi_clip,
    quantize_tick_swung_checked,
    split_clip_bounds,
    tala_position_at_tick,
    tick_to_bar_beat_tick,
    ticks_to_sample_count,
    validate_block_frames,
    validate_positive_finite,
    validate_ppqn,
    validate_sample_rate,
    validate_tempo_bpm,
)


def _dummy_event() -> ScheduledEvent:
    return ScheduledEvent.default()


def test_hostile_subnormals_neg_zero_and_non_finite_rejected_or_canonicalized() -> None:
    bad_floats = [
        0.0,
        -0.0,
        1.0e-31,
        5.0e-324,
        -1.0e-31,
        -1.0,
        float("nan"),
        float("inf"),
        float("-inf"),
    ]
    for bad in bad_floats:
        with pytest.raises(TimelineError) as exc:
            validate_positive_finite("x", bad)
        assert exc.value.kind == TimelineErrorKind.INVALID_PARAMETER

    assert validate_positive_finite("x", SUBNORMAL_THRESHOLD) == SUBNORMAL_THRESHOLD

    for tiny in (-0.0, 1.0e-35, -1.0e-35, 5.0e-324, -5.0e-324):
        clean = canonicalize_float("f", tiny)
        assert clean == 0.0
        assert math.copysign(1.0, clean) > 0.0

        note_pb = NoteEvent.new(0, 120, 0, 60, 100, tiny, 0.0, 0.0)
        assert (
            note_pb.pitch_bend_cents == 0.0
            and math.copysign(1.0, note_pb.pitch_bend_cents) > 0.0
        )

    for nonneg_tiny in (-0.0, 1.0e-35, 5.0e-324):
        q = QuantizeConfig.new(
            GridDivision.Quarter, GridModifier.Straight, nonneg_tiny, nonneg_tiny
        )
        assert q.strength == 0.0 and math.copysign(1.0, q.strength) > 0.0
        assert q.swing == 0.0 and math.copysign(1.0, q.swing) > 0.0

        note = NoteEvent.new(0, 120, 0, 60, 100, nonneg_tiny, nonneg_tiny, nonneg_tiny)
        assert (
            note.pitch_bend_cents == 0.0
            and math.copysign(1.0, note.pitch_bend_cents) > 0.0
        )
        assert note.timbre == 0.0 and math.copysign(1.0, note.timbre) > 0.0
        assert note.pressure == 0.0 and math.copysign(1.0, note.pressure) > 0.0

        pt = AutomationPoint.new(0, nonneg_tiny)
        assert pt.value == 0.0 and math.copysign(1.0, pt.value) > 0.0

    for bad_sr in (
        0.0,
        -0.0,
        1.0e-35,
        7_999.99,
        384_000.01,
        float("nan"),
        float("inf"),
    ):
        with pytest.raises(TimelineError):
            validate_sample_rate(bad_sr)

    for bad_bpm in (
        0.0,
        -0.0,
        1.0e-35,
        19.99,
        400.01,
        float("nan"),
        float("-inf"),
    ):
        with pytest.raises(TimelineError):
            validate_tempo_bpm(bad_bpm)


def test_hostile_python_bool_huge_int_and_width_bounds() -> None:
    # Explicit bool rejection (bool is a subclass of int in Python).
    for b in (True, False):
        with pytest.raises(TimelineError) as exc:
            validate_ppqn(b)  # type: ignore[arg-type]
        assert exc.value.kind == TimelineErrorKind.INVALID_PARAMETER

        with pytest.raises(TimelineError):
            validate_block_frames(b)  # type: ignore[arg-type]

        with pytest.raises(TimelineError):
            validate_positive_finite("x", b)  # type: ignore[arg-type]

        with pytest.raises(TimelineError):
            canonicalize_float("x", b)  # type: ignore[arg-type]

        with pytest.raises(TimelineError):
            NoteEvent.new(b, 10, 0, 60, 100)  # type: ignore[arg-type]

        with pytest.raises(TimelineError):
            ticks_to_sample_count(b, 480, 12_000, 48_000)  # type: ignore[arg-type]

    # OverflowError guard for huge ints exceeding IEEE-754 float64 range.
    huge = 10**400
    for val in (huge, -huge):
        with pytest.raises(TimelineError) as exc:
            canonicalize_float("x", val)  # type: ignore[arg-type]
        assert exc.value.kind == TimelineErrorKind.INVALID_PARAMETER

        with pytest.raises(TimelineError):
            validate_positive_finite("x", val)  # type: ignore[arg-type]

        with pytest.raises(TimelineError):
            validate_sample_rate(val)  # type: ignore[arg-type]

        with pytest.raises(TimelineError):
            validate_tempo_bpm(val)  # type: ignore[arg-type]

    # Explicit u8/u16/u32/u64/i64 width bounds.
    with pytest.raises(TimelineError):
        NoteEvent.new(-1, 10, 0, 60, 100)
    with pytest.raises(TimelineError):
        NoteEvent.new(U64_MAX + 1, 10, 0, 60, 100)
    with pytest.raises(TimelineError):
        NoteEvent.new(0, 10, U8_MAX + 1, 60, 100)
    with pytest.raises(TimelineError):
        ticks_to_sample_count(0, U16_MAX + 1, 12_000, 48_000)
    with pytest.raises(TimelineError):
        ticks_to_sample_count(0, 480, U32_MAX + 1, 48_000)
    with pytest.raises(TimelineError):
        tala_position_at_tick(U64_MAX + 1, 480, 16)

    tl = Timeline.new(480, 48_000.0, 120.0)
    trk = tl.add_track("T", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    src = tl.register_source(
        ClipSourceKind.Midi(
            MidiClip.new(480, [NoteEvent.new(0, 10, 0, 60, 100)])
        )
    )
    cid = tl.place_clip(trk, src, 0, 480, 0, 1.0)
    with pytest.raises(TimelineError):
        tl.slip_clip(trk, cid, I64_MIN - 1)
    with pytest.raises(TimelineError):
        tl.slip_clip(trk, cid, I64_MAX + 1)


def test_hostile_note_and_clip_guards() -> None:
    with pytest.raises(TimelineError) as exc:
        NoteEvent.new(0, 0, 0, 60, 100)
    assert exc.value.kind == TimelineErrorKind.INVALID_PARAMETER
    assert exc.value.field == "duration_ticks"

    with pytest.raises(TimelineError) as exc:
        NoteEvent.new(U64_MAX, 1, 0, 60, 100)
    assert exc.value.kind == TimelineErrorKind.ARITHMETIC_OVERFLOW

    for args in (
        (0, 10, 16, 60, 100, 0.0, 0.0, 0.0),
        (0, 10, 0, 128, 100, 0.0, 0.0, 0.0),
        (0, 10, 0, 60, 128, 0.0, 0.0, 0.0),
        (0, 10, 0, 60, 100, 9_600.1, 0.0, 0.0),
        (0, 10, 0, 60, 100, -9_600.1, 0.0, 0.0),
        (0, 10, 0, 60, 100, 0.0, 1.01, 0.0),
        (0, 10, 0, 60, 100, 0.0, 0.0, -0.01),
    ):
        with pytest.raises(TimelineError):
            NoteEvent.new(*args)

    a = NoteEvent.new(100, 200, 0, 60, 100)
    b_overlap = NoteEvent.new(250, 100, 0, 60, 100)
    c_adjacent = NoteEvent.new(300, 100, 0, 60, 100)
    d_other_note = NoteEvent.new(150, 100, 0, 61, 100)

    with pytest.raises(TimelineError) as exc:
        MidiClip.new(500, [a, b_overlap])
    assert exc.value.kind == TimelineErrorKind.OVERLAP

    valid_clip = MidiClip.new(500, [a, c_adjacent, d_other_note])
    before = valid_clip.clone()
    with pytest.raises(TimelineError) as exc:
        valid_clip.add_note(b_overlap)
    assert exc.value.kind == TimelineErrorKind.OVERLAP
    assert valid_clip == before

    with pytest.raises(TimelineError):
        MidiClip.new(0, [])
    with pytest.raises(TimelineError):
        AudioClip.new(0, 100, 48_000.0, 2)
    with pytest.raises(TimelineError):
        AudioClip.new(100, 0, 48_000.0, 2)
    with pytest.raises(TimelineError):
        AudioClip.new(100, 100, 48_000.0, 0)
    with pytest.raises(TimelineError):
        AudioClip.new(100, 100, 48_000.0, 9)
    with pytest.raises(TimelineError):
        AutomationClip.new(0, [])

    too_many = [NoteEvent.new(0, 1, 0, 60, 100)] * (MAX_EVENTS_PER_CLIP + 1)
    with pytest.raises(TimelineError) as exc:
        MidiClip.new(100, too_many)
    assert exc.value.kind == TimelineErrorKind.LIMIT_EXCEEDED
    assert exc.value.limit == "MAX_EVENTS_PER_CLIP"

    p0 = AutomationPoint.new(10, 0.5)
    p1 = AutomationPoint.new(10, 0.6)
    with pytest.raises(TimelineError):
        AutomationClip.new(100, [p0, p1])


def test_hostile_quantize_transport_and_tala_bounds() -> None:
    with pytest.raises(TimelineError):
        validate_ppqn(0)
    with pytest.raises(TimelineError):
        validate_ppqn(32_768)
    with pytest.raises(TimelineError):
        validate_block_frames(0)
    with pytest.raises(TimelineError) as exc:
        validate_block_frames(MAX_BLOCK_FRAMES + 1)
    assert exc.value.kind == TimelineErrorKind.LIMIT_EXCEEDED
    assert exc.value.limit == "MAX_BLOCK_FRAMES"

    with pytest.raises(TimelineError):
        grid_ticks_checked(1, GridDivision.SixtyFourth, GridModifier.Straight)

    with pytest.raises(TimelineError):
        quantize_tick_swung_checked(100, 0, 1_000, 0)
    with pytest.raises(TimelineError):
        quantize_tick_swung_checked(100, MAX_GRID_TICKS + 1, 1_000, 0)
    with pytest.raises(TimelineError):
        quantize_tick_swung_checked(100, 120, 1_001, 0)
    with pytest.raises(TimelineError):
        quantize_tick_swung_checked(100, 120, 1_000, 751)

    n1 = NoteEvent.new(10, 200, 0, 60, 100)
    n2 = NoteEvent.new(220, 100, 0, 60, 100)
    clip = MidiClip.new(480, [n1, n2])
    q_cfg = QuantizeConfig.new(GridDivision.Quarter, GridModifier.Straight, 1.0, 0.0)
    with pytest.raises(TimelineError) as exc:
        quantize_midi_clip(clip, 480, q_cfg)
    assert exc.value.kind == TimelineErrorKind.OVERLAP

    with pytest.raises(TimelineError):
        TimeSignature.new(0, 4)
    with pytest.raises(TimelineError):
        TimeSignature.new(65, 4)
    for bad_den in (0, 3, 5, 6, 7, 12, 64):
        with pytest.raises(TimelineError):
            TimeSignature.new(4, bad_den)
    with pytest.raises(TimelineError):
        tick_to_bar_beat_tick(0, 1, 4, 8)
    with pytest.raises(TimelineError):
        ticks_to_sample_count(U64_MAX, 1, 2_000, 384_000)

    with pytest.raises(TimelineError):
        tala_position_at_tick(0, 0, 16)
    with pytest.raises(TimelineError):
        tala_position_at_tick(0, 480, 0)
    with pytest.raises(TimelineError):
        tala_position_at_tick(0, 480, 129)
    with pytest.raises(TimelineError):
        TalaGrid.custom(480, [])
    with pytest.raises(TimelineError):
        TalaGrid.custom(480, [(0, VibhagMarker.Sam)])
    with pytest.raises(TimelineError):
        TalaGrid.custom(480, [(17, VibhagMarker.Sam)])

    with pytest.raises(TimelineError):
        TempoMap.from_points([])
    with pytest.raises(TimelineError):
        TempoMap.from_points([TempoPoint.new(10, 120.0, TempoCurve.Constant)])

    tm = TempoMap.new(120.0)
    tm_snap = tm.clone()
    with pytest.raises(TimelineError):
        tm.set_point(TempoPoint.new(480, 19.0, TempoCurve.Constant))
    assert tm == tm_snap
    assert MAX_TEMPO_POINTS == 65_536

    tr = Transport.new(480, 48_000.0, 120.0)
    tr_snap = tr.clone()
    with pytest.raises(TimelineError):
        tr.set_loop_region(480, 480)
    with pytest.raises(TimelineError):
        tr.set_loop_region(960, 480)
    with pytest.raises(TimelineError):
        tr.set_time_signature(TimeSignature(numerator=4, denominator=3))
    assert tr == tr_snap


def test_hostile_timeline_caps_and_transactional_scheduler() -> None:
    tl = Timeline.new(480, 48_000.0, 120.0)
    for i in range(MAX_TRACKS):
        tl.add_track(f"T{i}", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    tracks_before = len(tl.tracks())
    with pytest.raises(TimelineError) as exc:
        tl.add_track("Overflow", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    assert exc.value.kind == TimelineErrorKind.LIMIT_EXCEEDED
    assert exc.value.limit == "MAX_TRACKS"
    assert len(tl.tracks()) == tracks_before

    tl2 = Timeline.new(480, 48_000.0, 120.0)
    with pytest.raises(TimelineError):
        tl2.add_track("", TrackKind.Midi, PlacementPolicy.Layered)
    with pytest.raises(TimelineError):
        tl2.add_track("a" * 129, TrackKind.Midi, PlacementPolicy.Layered)

    t_id = tl2.add_track("Main", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    n1 = NoteEvent.new(0, 120, 0, 60, 100)
    src_id = tl2.register_source(ClipSourceKind.Midi(MidiClip.new(480, [n1])))
    c1 = tl2.place_clip(t_id, src_id, 0, 480, 0, 1.0)

    with pytest.raises(TimelineError) as exc:
        tl2.place_clip(t_id, src_id, 240, 480, 0, 1.0)
    assert exc.value.kind == TimelineErrorKind.OVERLAP

    c2 = tl2.place_clip(t_id, src_id, 480, 480, 0, 1.0)
    with pytest.raises(TimelineError) as exc:
        tl2.trim_clip(t_id, c2, 240, 480)
    assert exc.value.kind == TimelineErrorKind.INVALID_PARAMETER

    with pytest.raises(TimelineError) as exc:
        tl2.trim_clip(t_id, c1, 0, 600)
    assert exc.value.kind == TimelineErrorKind.OVERLAP

    with pytest.raises(TimelineError):
        split_clip_bounds(U64_MAX, 1, 0, U64_MAX)
    with pytest.raises(TimelineError):
        tl2.split_clip(t_id, c1, 0)
    with pytest.raises(TimelineError):
        tl2.split_clip(t_id, c1, 480)
    with pytest.raises(TimelineError):
        tl2.slip_clip(t_id, c1, -1)
    with pytest.raises(TimelineError):
        tl2.slip_clip(t_id, c1, 480)
    with pytest.raises(TimelineError):
        tl2.set_clip_loop(t_id, c1, True, 0, 481)

    tl2.transport.set_state(TransportState.Playing)
    pos_before = tl2.transport.position_ticks()
    phase_before = tl2.transport.sub_tick_phase()
    samp_before = tl2.transport.position_samples()
    tiny_buf = [_dummy_event()]
    with pytest.raises(TimelineError) as exc:
        tl2.schedule_block(24_000, tiny_buf)
    assert exc.value.kind == TimelineErrorKind.BUFFER_TOO_SMALL
    assert tl2.transport.position_ticks() == pos_before
    assert tl2.transport.sub_tick_phase() == phase_before
    assert tl2.transport.position_samples() == samp_before
    assert MAX_CLIPS == 8_192


def test_hostile_non_integer_tempo_and_large_tick_precision() -> None:
    for bpm in (125.5, 130.0, 140.0, 170.0):
        tl = Timeline.new(480, 48_000.0, bpm)
        trk = tl.add_track("Lead", TrackKind.Midi, PlacementPolicy.NonOverlapping)
        n1 = NoteEvent.new(0, 120, 0, 60, 100)
        n2 = NoteEvent.new(240, 120, 0, 64, 110)
        src = tl.register_source(ClipSourceKind.Midi(MidiClip.new(480, [n1, n2])))
        tl.place_clip(trk, src, 0, 480, 0, 1.0)
        tl.transport.set_state(TransportState.Playing)

        tl_chunk = tl.clone()
        total_frames = 48_000
        single_events = tl.schedule_block(total_frames)

        chunk_events: list[ScheduledEvent] = []
        chunk_buf = [_dummy_event() for _ in range(16)]
        for frame in range(total_frames):
            n = tl_chunk.schedule_block(1, chunk_buf)
            for ev in chunk_buf[:n]:
                chunk_events.append(
                    ScheduledEvent(
                        sample_offset=ev.sample_offset + frame,
                        track_id=ev.track_id,
                        clip_id=ev.clip_id,
                        tick=ev.tick,
                        kind=ev.kind,
                    )
                )

        assert len(single_events) == 4
        assert len(chunk_events) == len(single_events)
        assert tl.transport.position_ticks() == tl_chunk.transport.position_ticks()
        assert (
            tl.transport.position_samples()
            == tl_chunk.transport.position_samples()
        )

    tl_hi = Timeline.new(480, 48_000.0, 120.0)
    big_tick = (1 << 53) + 1
    tl_hi.transport.locate_tick(big_tick)
    assert tl_hi.transport.position_ticks() == big_tick
    tl_hi.transport.set_state(TransportState.Playing)
    out = [_dummy_event() for _ in range(8)]
    n = tl_hi.schedule_block(1, out)
    assert n == 0
    assert tl_hi.transport.position_ticks() >= big_tick

    tr = Transport.new(480, 48_000.0, 120.0)
    tr_snap = tr.clone()
    with pytest.raises(TimelineError) as exc:
        tr.locate_tick(1 << 63)
    assert exc.value.kind == TimelineErrorKind.ARITHMETIC_OVERFLOW
    assert tr == tr_snap


def test_hostile_note_offs_ordering_audio_slice_and_split_bounds() -> None:
    tl = Timeline.new(480, 48_000.0, 120.0)
    trk = tl.add_track("Midi", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    n1 = NoteEvent.new(0, 480, 0, 60, 100)
    src = tl.register_source(ClipSourceKind.Midi(MidiClip.new(480, [n1])))
    tl.place_clip(trk, src, 0, 480, 0, 1.0)
    tl.transport.set_loop_region(0, 480)
    tl.transport.set_loop_enabled(True)
    tl.transport.set_state(TransportState.Playing)

    out = [_dummy_event() for _ in range(32)]
    count = tl.schedule_block(25_000, out)
    assert count >= 4
    assert isinstance(out[0].kind, ScheduledEventKind.NoteOn)
    assert isinstance(out[1].kind, ScheduledEventKind.NoteOff)
    assert isinstance(out[2].kind, ScheduledEventKind.LoopWrap)
    assert isinstance(out[3].kind, ScheduledEventKind.NoteOn)
    assert out[1].sample_offset == out[2].sample_offset == out[3].sample_offset

    tl_aud = Timeline.new(480, 48_000.0, 120.0)
    atrk = tl_aud.add_track("Audio", TrackKind.Audio, PlacementPolicy.NonOverlapping)
    asrc = tl_aud.register_source(
        ClipSourceKind.Audio(AudioClip.new(960, 48_000, 48_000.0, 2))
    )
    aclip = tl_aud.place_clip(atrk, asrc, 240, 480, 0, 1.0)
    tl_aud.transport.set_state(TransportState.Playing)
    aout = [_dummy_event() for _ in range(16)]
    an = tl_aud.schedule_block(24_000, aout)
    slices = [
        (e.sample_offset, e.tick, e.kind.frame_count)
        for e in aout[:an]
        if isinstance(e.kind, ScheduledEventKind.AudioSlice)
    ]
    assert len(slices) == 1
    assert slices[0][1] == 240
    assert slices[0][2] > 1

    tl_aud.set_clip_loop(atrk, aclip, True, 0, 240)
    tl_aud.set_clip_loop(atrk, aclip, False, 0, 240)

    atrk2 = tl_aud.add_track("Audio2", TrackKind.Audio, PlacementPolicy.Layered)
    c_long = tl_aud.place_clip(atrk2, asrc, 0, 1_200, 0, 1.0)
    snap_clips = tl_aud.tracks()[1].clips()
    with pytest.raises(TimelineError) as exc:
        tl_aud.split_clip(atrk2, c_long, 960)
    assert exc.value.kind == TimelineErrorKind.INVALID_PARAMETER
    assert exc.value.field == "split_tick"
    assert tl_aud.tracks()[1].clips() == snap_clips


def test_hostile_u64_max_scheduler_no_panic_or_dos() -> None:
    tl_tala = Timeline.new(32_767, 8_000.0, 20.0)
    tl_tala.set_emit_tala_markers(True)
    tl_tala.transport.locate_tick(U64_MAX - 10)
    tl_tala.transport.set_state(TransportState.Playing)
    out = [_dummy_event() for _ in range(16)]
    assert tl_tala.schedule_block(5, out) == 0

    tl_tala2 = Timeline.new(32_767, 8_000.0, 20.0)
    tl_tala2.set_emit_tala_markers(True)
    tl_tala2.transport.locate_tick(U64_MAX - 15)
    tl_tala2.transport.set_state(TransportState.Playing)
    tl_tala2.schedule_block(5, out)

    tl_midi = Timeline.new(32_767, 8_000.0, 20.0)
    trk = tl_midi.add_track("M", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    n_long = NoteEvent.new(0, 10_000, 0, 60, 100)
    n_past_trim = NoteEvent.new(8_000, 1_000, 0, 64, 100)
    src = tl_midi.register_source(
        ClipSourceKind.Midi(MidiClip.new(10_000, [n_long, n_past_trim]))
    )
    tl_midi.place_clip(trk, src, U64_MAX - 5_000, 4_000, 0, 1.0)
    tl_midi.transport.locate_tick(U64_MAX - 5_000)
    tl_midi.transport.set_state(TransportState.Playing)
    n2 = tl_midi.schedule_block(1, out)
    assert n2 == 1
    assert isinstance(out[0].kind, ScheduledEventKind.NoteOn)
    assert out[0].kind.note == 60

    with pytest.raises(TimelineError) as exc:
        tick_to_bar_beat_tick(U64_MAX, 8, 1, 32)
    assert exc.value.kind == TimelineErrorKind.ARITHMETIC_OVERFLOW

    with pytest.raises(TimelineError) as exc:
        tala_position_at_tick(U64_MAX, 1, 1)
    assert exc.value.kind == TimelineErrorKind.ARITHMETIC_OVERFLOW

    with pytest.raises(TimelineError) as exc:
        quantize_tick_swung_checked(U64_MAX, 1, 0, 750)
    assert exc.value.kind == TimelineErrorKind.ARITHMETIC_OVERFLOW


def test_hostile_max_scheduled_events_atomic_cap() -> None:
    from daw_timeline.error import MAX_SCHEDULED_EVENTS as ERR_MAX_EVENTS

    assert MAX_SCHEDULED_EVENTS == 65_536
    assert ERR_MAX_EVENTS == MAX_SCHEDULED_EVENTS

    tl = Timeline.new(32_767, 8_000.0, 400.0)
    tl.transport.set_tala(TalaGrid.custom(1, [(1, VibhagMarker.Sam)]))
    tl.set_emit_tala_markers(True)
    tl.transport.set_state(TransportState.Playing)

    pos_before = tl.transport.position_ticks()
    phase_before = tl.transport.sub_tick_phase()
    samp_before = tl.transport.position_samples()
    state_before = tl.transport.state()

    with pytest.raises(TimelineError) as exc:
        tl.schedule_block(4_096)
    assert exc.value.kind == TimelineErrorKind.LIMIT_EXCEEDED
    assert exc.value.limit == "MAX_SCHEDULED_EVENTS"
    assert exc.value.actual == MAX_SCHEDULED_EVENTS + 1
    assert exc.value.max == MAX_SCHEDULED_EVENTS
    assert tl.transport.position_ticks() == pos_before
    assert tl.transport.sub_tick_phase() == phase_before
    assert tl.transport.position_samples() == samp_before
    assert tl.transport.state() == state_before

    tl_loop = Timeline.new(32_767, 8_000.0, 400.0)
    trk = tl_loop.add_track("Dense", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    src = tl_loop.register_source(
        ClipSourceKind.Midi(MidiClip.new(4, [NoteEvent.new(0, 1, 0, 60, 100)]))
    )
    cid = tl_loop.place_clip(trk, src, 0, 10_000_000, 0, 1.0)
    tl_loop.set_clip_loop(trk, cid, True, 0, 1)
    tl_loop.transport.set_state(TransportState.Playing)
    tr_snap = tl_loop.transport.clone()

    with pytest.raises(TimelineError) as exc2:
        tl_loop.schedule_block(4_096)
    assert exc2.value.kind == TimelineErrorKind.LIMIT_EXCEEDED
    assert exc2.value.limit == "MAX_SCHEDULED_EVENTS"
    assert tl_loop.transport == tr_snap


def test_hostile_128_looped_empty_and_sparse_clips_bounded_time() -> None:
    for sparse in (False, True):
        tl = Timeline.new(32_767, 8_000.0, 400.0)
        midi_notes = [NoteEvent.new(1_000, 100, 0, 60, 100)] if sparse else []
        auto_pts = [AutomationPoint.new(1_000, 0.5)] if sparse else []
        midi_src = tl.register_source(
            ClipSourceKind.Midi(MidiClip.new(2_000_000, midi_notes))
        )
        auto_src = tl.register_source(
            ClipSourceKind.Automation(AutomationClip.new(2_000_000, auto_pts))
        )
        for i in range(64):
            tm = tl.add_track(f"M{i}", TrackKind.Midi, PlacementPolicy.NonOverlapping)
            cm = tl.place_clip(tm, midi_src, 0, 10_000_000, 0, 1.0)
            tl.set_clip_loop(
                tm, cm, True, 0, 1_000_000 if sparse else 1
            )
            ta = tl.add_track(
                f"A{i}", TrackKind.Automation, PlacementPolicy.NonOverlapping
            )
            ca = tl.place_clip(ta, auto_src, 0, 10_000_000, 0, 1.0)
            tl.set_clip_loop(
                ta, ca, True, 0, 1_000_000 if sparse else 1
            )
        tl.transport.set_state(TransportState.Playing)
        t0 = time.monotonic()
        evs = tl.schedule_block(MAX_BLOCK_FRAMES)
        elapsed = time.monotonic() - t0
        assert elapsed < 15.0
        expected = (64 * 4 + 64 * 2) if sparse else 0
        assert len(evs) == expected
        assert tl.transport.position_samples() == MAX_BLOCK_FRAMES


def test_hostile_looped_clip_bisect_preloop_wrap_and_parity() -> None:
    # Looped MIDI with pre-loop note, wrap-crossing note, and inner note
    tl = Timeline.new(480, 48_000.0, 120.0)
    tm = tl.add_track("M", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    tau = tl.add_track("A", TrackKind.Automation, PlacementPolicy.NonOverlapping)
    ta = tl.add_track("Aud", TrackKind.Audio, PlacementPolicy.NonOverlapping)

    n_pre = NoteEvent.new(5, 10, 0, 58, 90)
    n_inner = NoteEvent.new(25, 10, 0, 60, 100)
    n_cross = NoteEvent.new(40, 30, 0, 62, 110)
    msrc = tl.register_source(
        ClipSourceKind.Midi(MidiClip.new(100, [n_pre, n_inner, n_cross]))
    )
    cm = tl.place_clip(tm, msrc, 0, 200, 0, 1.0)
    tl.set_clip_loop(tm, cm, True, 20, 40)

    ausrc = tl.register_source(
        ClipSourceKind.Automation(
            AutomationClip.new(
                100,
                [
                    AutomationPoint.new(5, 0.2),
                    AutomationPoint.new(30, 0.7),
                ],
            )
        )
    )
    cau = tl.place_clip(tau, ausrc, 0, 200, 0, 1.0)
    tl.set_clip_loop(tau, cau, True, 20, 40)

    asrc = tl.register_source(
        ClipSourceKind.Audio(AudioClip.new(100, 10_000, 48_000.0, 2))
    )
    ca = tl.place_clip(ta, asrc, 0, 200, 0, 1.0)
    tl.set_clip_loop(ta, ca, True, 20, 40)

    tl.transport.set_loop_region(0, 120)
    tl.transport.set_loop_enabled(True)
    tl.transport.set_state(TransportState.Playing)

    evs = tl.schedule_block(20_000)
    note_ons = [
        (e.tick, e.kind.note)
        for e in evs
        if isinstance(e.kind, ScheduledEventKind.NoteOn)
    ]
    note_offs = [
        (e.tick, e.kind.note)
        for e in evs
        if isinstance(e.kind, ScheduledEventKind.NoteOff)
    ]
    auto_vals = [
        (e.tick, e.kind.value)
        for e in evs
        if isinstance(e.kind, ScheduledEventKind.AutomationValue)
    ]
    audio_slices = [
        e.tick for e in evs if isinstance(e.kind, ScheduledEventKind.AudioSlice)
    ]
    assert (5, 58) in note_ons
    assert (15, 58) in note_offs
    assert (25, 60) in note_ons
    assert (35, 60) in note_offs
    assert (60, 62) in note_offs
    assert (65, 60) in note_ons
    assert (5, 0.2) in auto_vals
    assert (30, 0.7) in auto_vals
    assert (70, 0.7) in auto_vals
    assert 60 in audio_slices and 100 in audio_slices

    # Non-looped MIDI with source_offset skipping an early note and clip_end clamping
    tl2 = Timeline.new(480, 48_000.0, 120.0)
    tm2 = tl2.add_track("M2", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    m2 = tl2.register_source(
        ClipSourceKind.Midi(
            MidiClip.new(
                200,
                [
                    NoteEvent.new(0, 50, 0, 48, 80),
                    NoteEvent.new(60, 100, 0, 64, 100),
                ],
            )
        )
    )
    tl2.place_clip(tm2, m2, 0, 80, 20, 1.0)
    tl2.transport.set_state(TransportState.Playing)
    evs2 = tl2.schedule_block(15_000)
    assert [
        (e.tick, e.kind.note)
        for e in evs2
        if isinstance(e.kind, ScheduledEventKind.NoteOn)
    ] == [(40, 64)]
    assert [
        (e.tick, e.kind.note)
        for e in evs2
        if isinstance(e.kind, ScheduledEventKind.NoteOff)
    ] == [(80, 64)]


def test_hostile_bytearray_neg_subnormals_and_exhausted_clips_skip() -> None:
    with pytest.raises(TimelineError):
        MidiClip.new(100, bytearray())  # type: ignore[arg-type]
    with pytest.raises(TimelineError):
        AutomationClip.new(100, bytearray())  # type: ignore[arg-type]

    # Negative hardware subnormal -5e-324 must be rejected on [0.0, ...] fields
    with pytest.raises(TimelineError):
        AutomationPoint.new(0, -5e-324)
    with pytest.raises(TimelineError):
        NoteEvent.new(0, 10, 0, 60, 100, 0.0, -5e-324, 0.0)
    with pytest.raises(TimelineError):
        QuantizeConfig.new(GridDivision.Quarter, GridModifier.Straight, -5e-324, 0.0)

    tl = Timeline.new(480, 48_000.0, 120.0)
    trk = tl.add_track("M", TrackKind.Midi, PlacementPolicy.NonOverlapping)
    src = tl.register_source(
        ClipSourceKind.Midi(MidiClip.new(100, [NoteEvent.new(0, 10, 0, 60, 100)]))
    )
    with pytest.raises(TimelineError):
        tl.place_clip(trk, src, 0, 100, 0, -5e-324)

    # Exhausted clips past clip_end use U64_MAX + 1 sentinel for O(1) skip
    tl_fast = Timeline.new(32_767, 8_000.0, 400.0)
    src_fast = tl_fast.register_source(
        ClipSourceKind.Midi(MidiClip.new(100, [NoteEvent.new(0, 10, 0, 60, 100)]))
    )
    for t_i in range(64):
        tk = tl_fast.add_track(f"T{t_i}", TrackKind.Midi, PlacementPolicy.Layered)
        for c_i in range(16):
            tl_fast.place_clip(tk, src_fast, c_i * 2, 10, 0, 1.0)
    tl_fast.transport.locate_tick(1_000)
    tl_fast.transport.set_state(TransportState.Playing)
    assert tl_fast.schedule_block(8_192) == []
