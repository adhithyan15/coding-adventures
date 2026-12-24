"""Hostile-input & security regression suite for audio-midi-editing (AUD09).

Exercises CWE-20 (NaN/Inf/subnormals/bools/bad sequences), CWE-190/369
(overflow & zero division), CWE-400/407/789 (MAX_EVENTS, MAX_ALLOC_BYTES,
WorkBudget exhaustion & zeroing), and CWE-674/835 (iterative RDP).
"""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_midi_editing import (
    MAX_ALLOC_BYTES,
    MAX_AUDIO_SAMPLES,
    MAX_CHORD_VOICES,
    MAX_CURVE_POINTS,
    MAX_CURVE_VALUE,
    MAX_EVENTS,
    MAX_GRID_TICKS,
    MAX_GROOVE_OFFSET_TICKS,
    MAX_GROOVE_STEPS,
    MAX_HUMANIZE_DURATION_TICKS,
    MAX_HUMANIZE_TIMING_TICKS,
    MAX_INTERP_POINTS,
    MAX_MIDI_BYTES,
    MAX_PPQN,
    MAX_TICK,
    MAX_TRACKS,
    MAX_WORK_BUDGET,
    U64_MAX,
    AnalysisFrame,
    ArpConfig,
    ArpDirection,
    AudioTranscriptionConfig,
    ChannelMessage,
    ChordQuality,
    CurveInterpolation,
    CurvePoint,
    FrameTranscriptionConfig,
    GridDivision,
    GrooveStep,
    GrooveTemplate,
    HumanizeConfig,
    MidiEditError,
    MidiEvent,
    MidiFile,
    MidiTrack,
    MpeConfiguration,
    MpeMemberState,
    MpeProcessor,
    MpeZoneConfig,
    MpeZoneKind,
    NotePitch,
    PianoRollNote,
    RagaDirection,
    RagaId,
    ScaleSnapMode,
    SmfFormat,
    SplitMix64,
    TimeDivision,
    TranscriptionResult,
    TuningOutputMode,
    TupletRatio,
    WesternScale,
    WorkAllocState,
    WorkBudget,
    arpeggiate,
    compute_tuplet_grid_ticks_nat,
    decode_vlq,
    encode_smf,
    encode_vlq,
    generate_chord,
    grid_ticks_checked,
    humanize_notes,
    interpolate_curve,
    midi_track_to_notes,
    mpe_bend_14_signed_nat,
    mpe_pitch_bend_cents_x1000,
    mpe_pitch_bend_semitones,
    notes_to_midi_file,
    parse_smf,
    quantize_and_apply_groove,
    quantize_tick_swung_checked,
    rdp_step_budget_nat,
    resample_curve_uniform,
    resolve_work_budget,
    rms_energy,
    semitones_to_pitch_bend_14,
    snap_notes_to_scale,
    thin_curve_rdp,
    transcribe_audio_to_notes,
    transcribe_frames_to_notes,
    validate_bytes_input,
    validate_event_budget_nat,
    validate_ppqn_nat,
    validate_tick,
    validate_u64,
)


def test_rejects_exceeding_max_caps() -> None:
    budget = WorkBudget.default_max()
    base_note = PianoRollNote.new(0, 120, 0, 60, 100)
    too_many_notes = [base_note] * (MAX_EVENTS + 1)
    groove = GrooveTemplate.straight(120)
    with raises(MidiEditError) as ei:
        quantize_and_apply_groove(too_many_notes, 120, groove, False, budget)
    assert ei.value.kind == "LimitExceeded"  # type: ignore[attr-defined]
    assert ei.value.limit == "MAX_EVENTS"  # type: ignore[attr-defined]

    with raises(MidiEditError) as ei2:
        ArpConfig(ArpDirection.Up, 1, 120, 0.5, MAX_EVENTS + 1, 0, None)
    assert ei2.value.limit == "MAX_EVENTS"  # type: ignore[attr-defined]

    curve = [CurvePoint.new(0, 1.0)] * (MAX_CURVE_POINTS + 1)
    with raises(MidiEditError) as ei3:
        thin_curve_rdp(curve, 0.1, budget)
    assert ei3.value.limit == "MAX_CURVE_POINTS"  # type: ignore[attr-defined]

    small_curve = [CurvePoint.new(0, 0.0), CurvePoint.new(100, 100.0)]
    too_many_ticks = [10] * (MAX_INTERP_POINTS + 1)
    with raises(MidiEditError) as ei4:
        interpolate_curve(
            small_curve, too_many_ticks, CurveInterpolation.Linear, budget
        )
    assert ei4.value.limit == "MAX_INTERP_POINTS"  # type: ignore[attr-defined]

    huge_audio = [0.0] * (MAX_AUDIO_SAMPLES + 1)
    with raises(MidiEditError) as ei5:
        transcribe_audio_to_notes(
            huge_audio, 16_000.0, AudioTranscriptionConfig(), budget
        )
    assert ei5.value.limit == "MAX_AUDIO_SAMPLES"  # type: ignore[attr-defined]

    with raises(MidiEditError):
        ChordQuality.Custom([0] * (MAX_CHORD_VOICES + 1))

    with raises(MidiEditError):
        GrooveTemplate(120, 0.0, 1.0, [GrooveStep.identity()] * (MAX_GROOVE_STEPS + 1))


def test_rejects_bad_sequences_and_booleans_upfront() -> None:
    bad_seqs: list[object] = [
        "1234",
        b"1234",
        bytearray(b"1234"),
        memoryview(b"1234"),
        {1, 2, 3},
        (x for x in range(10)),
        123,
    ]
    for bad in bad_seqs:
        with raises(MidiEditError):
            humanize_notes(bad, HumanizeConfig(1, 5, 5, 5, True))  # type: ignore[arg-type]
        with raises(MidiEditError):
            thin_curve_rdp(bad, 0.1)  # type: ignore[arg-type]
        with raises(MidiEditError):
            transcribe_audio_to_notes(bad, 16_000.0)  # type: ignore[arg-type]
        with raises(MidiEditError):
            ChordQuality.Custom(bad)  # type: ignore[arg-type]

    # Booleans rejected everywhere an int or float is expected
    for bval in (True, False):
        with raises(MidiEditError):
            WorkBudget(bval)  # type: ignore[arg-type]
        with raises(MidiEditError):
            WorkBudget(100, bval)  # type: ignore[arg-type]
        with raises(MidiEditError):
            WorkBudget(100).charge(bval)  # type: ignore[arg-type]
        with raises(MidiEditError):
            PianoRollNote.new(bval, 120, 0, 60, 100)  # type: ignore[arg-type]
        with raises(MidiEditError):
            PianoRollNote.with_mpe(0, 120, 0, 60, 100, bval, 64, 0)  # type: ignore[arg-type]
        with raises(MidiEditError):
            CurvePoint.new(0, bval)  # type: ignore[arg-type]
        with raises(MidiEditError):
            SplitMix64(bval)  # type: ignore[arg-type]
        with raises(MidiEditError):
            resolve_work_budget("not_a_budget")  # type: ignore[arg-type]


def test_work_budget_hardening_alloc_and_zero_on_exhaustion() -> None:
    # WorkBudget(0) is allowed (>= 0) and fails closed on any positive charge
    zero_b = WorkBudget(0, 0)
    assert zero_b.remaining() == 0
    with raises(MidiEditError) as e_zero:
        zero_b.charge(1)
    assert e_zero.value.kind == "WorkBudgetExhausted"  # type: ignore[attr-defined]
    assert zero_b.remaining() == 0

    # Negative limits or units rejected
    with raises(MidiEditError):
        WorkBudget(-1)
    with raises(MidiEditError):
        WorkBudget(100, -1)
    with raises(MidiEditError):
        WorkBudget(MAX_WORK_BUDGET + 1)
    with raises(MidiEditError):
        WorkBudget(100, MAX_ALLOC_BYTES + 1)
    with raises(MidiEditError):
        WorkBudget(100).charge(-1)

    # Small alloc cap rejects larger output upfront and keeps spent work
    small_alloc = WorkBudget.with_limits(1_000_000, 1_024)
    notes = [PianoRollNote.new(0, 120, 0, 60, 100)] * 100
    with raises(MidiEditError) as e_alloc:
        humanize_notes(notes, HumanizeConfig(1, 5, 5, 5, True), small_alloc)
    assert e_alloc.value.limit == "MAX_ALLOC_BYTES"  # type: ignore[attr-defined]
    assert small_alloc.spent() == 100

    # Cumulative allocation cap across repeated calls
    cum = WorkBudget.with_limits(MAX_WORK_BUDGET, 8_192)
    curve = [CurvePoint.new(i * 10, float(i) * 0.5) for i in range(100)]
    _ = thin_curve_rdp(curve, 0.1, cum)
    assert cum.alloc_used() > 0
    hit_cap = False
    for _ in range(32):
        try:
            _ = thin_curve_rdp(curve, 0.1, cum)
        except MidiEditError as exc:
            assert exc.limit == "MAX_ALLOC_BYTES"
            hit_cap = True
            break
    assert hit_cap

    # Exhaustion zeroes _remaining = 0 so a smaller follow-up charge also fails
    tight = WorkBudget(250)
    pts = [CurvePoint.new(i * 10, float(i % 7) * 15.0) for i in range(100)]
    with raises(MidiEditError) as e_ex:
        thin_curve_rdp(pts, 0.01, tight)
    assert e_ex.value.kind == "WorkBudgetExhausted"  # type: ignore[attr-defined]
    assert tight.remaining() == 0
    with raises(MidiEditError) as e_ex2:
        tight.charge(1)
    assert e_ex2.value.kind == "WorkBudgetExhausted"  # type: ignore[attr-defined]


def test_degenerate_and_adversarial_rdp_curves() -> None:
    budget = WorkBudget.default_max()
    collinear = [CurvePoint.new(i * 10, float(i) * 0.25) for i in range(5_000)]
    thinned = thin_curve_rdp(collinear, 1.0e-9, budget)
    assert len(thinned) == 2
    assert thinned[0] == collinear[0]
    assert thinned[1] == collinear[-1]

    vertical = [
        CurvePoint.new(100, 0.0),
        CurvePoint.new(100, 50.0),
        CurvePoint.new(100, 100.0),
    ]
    thinned_v = thin_curve_rdp(vertical, 10.0, budget)
    assert len(thinned_v) == 2

    bad_order = [CurvePoint.new(100, 0.0), CurvePoint.new(50, 10.0)]
    with raises(MidiEditError):
        thin_curve_rdp(bad_order, 1.0, budget)

    with raises(MidiEditError):
        interpolate_curve(vertical, [100], CurveInterpolation.Linear, budget)

    convex = [CurvePoint.new(i * 10, float(i * i) * 0.01) for i in range(2_000)]
    bounded = WorkBudget(15_000)
    with raises(MidiEditError) as ei:
        thin_curve_rdp(convex, 1.0e-12, bounded)
    assert ei.value.kind == "WorkBudgetExhausted"  # type: ignore[attr-defined]
    assert bounded.remaining() == 0


def test_rejects_nan_inf_and_canonicalizes_subnormals() -> None:
    budget = WorkBudget.default_max()
    for bad in (math.nan, math.inf, -math.inf):
        with raises(MidiEditError) as e1:
            PianoRollNote.with_mpe(0, 120, 0, 60, 100, bad, 64, 0)
        assert e1.value.kind == "NonFiniteInput"  # type: ignore[attr-defined]
        with raises(MidiEditError):
            CurvePoint.new(0, bad)
        with raises(MidiEditError):
            GrooveStep(0, bad, 1.0)
        with raises(MidiEditError):
            GrooveTemplate.mpc_swing(120, bad, 1.0)
        with raises(MidiEditError):
            ArpConfig(ArpDirection.Up, 1, 120, bad, 4, 0, None)
        with raises(MidiEditError):
            AudioTranscriptionConfig(bpm=bad)
        with raises(MidiEditError):
            transcribe_audio_to_notes(
                [bad] * 128, 16_000.0, AudioTranscriptionConfig(), budget
            )

    pt_sub = CurvePoint.new(0, 1.0e-310)
    assert math.copysign(1.0, pt_sub.value) == 1.0 and pt_sub.value == 0.0
    pt_neg_zero = CurvePoint.new(0, -0.0)
    assert math.copysign(1.0, pt_neg_zero.value) == 1.0 and pt_neg_zero.value == 0.0
    n_sub = PianoRollNote.with_mpe(0, 120, 0, 60, 100, -1.0e-35, 64, 0)
    assert (
        n_sub.pitch_bend_cents == 0.0
        and math.copysign(1.0, n_sub.pitch_bend_cents) == 1.0
    )

    with raises(MidiEditError) as e_z:
        ArpConfig(ArpDirection.Up, 1, 120, 1.0e-32, 4, 0, None)
    assert e_z.value.kind == "ZeroDivision"  # type: ignore[attr-defined]


def test_rejects_invalid_domains_smf_and_dataclasses() -> None:
    budget = WorkBudget.default_max()
    with raises(MidiEditError):
        grid_ticks_checked(0, GridDivision.Quarter, None)
    with raises(MidiEditError):
        grid_ticks_checked(MAX_PPQN + 1, GridDivision.Quarter, None)
    with raises(MidiEditError):
        grid_ticks_checked(480, GridDivision.Quarter, TupletRatio(0, 2))
    with raises(MidiEditError):
        GrooveTemplate.mpc_swing(120, 0.76, 1.0)
    with raises(MidiEditError):
        GrooveTemplate.mpc_swing(120, -0.01, 1.0)
    with raises(MidiEditError):
        GrooveTemplate.mpc_swing(120, 0.5, 1.01)
    with raises(MidiEditError):
        quantize_tick_swung_checked(100, 0, 1000, 0)
    with raises(MidiEditError):
        quantize_tick_swung_checked(100, 120, 1001, 0)
    with raises(MidiEditError):
        quantize_tick_swung_checked(100, 120, 1000, 751)

    valid_note = [PianoRollNote.new(0, 120, 0, 60, 100)]
    with raises(MidiEditError):
        ScaleSnapMode.Western(12, WesternScale.Major)
    with raises(MidiEditError):
        ScaleSnapMode.Melakarta(60, 0)
    with raises(MidiEditError):
        ScaleSnapMode.Melakarta(60, 73)
    with raises(MidiEditError):
        ScaleSnapMode.CustomShrutis(60, [22])
    with raises(MidiEditError):
        ScaleSnapMode.CustomShrutis(60, [])
    with raises(MidiEditError):
        TuningOutputMode.MpeShrutiMicrotonal(10.0, 48)
    with raises(MidiEditError):
        TuningOutputMode.MpeShrutiMicrotonal(261.6, 0)

    with raises(MidiEditError):
        PianoRollNote.new(MAX_TICK, 1, 0, 60, 100)
    with raises(MidiEditError):
        PianoRollNote.new(MAX_TICK - 5, 10, 0, 60, 100)
    with raises(MidiEditError):
        PianoRollNote.new(0, 0, 0, 60, 100)
    with raises(MidiEditError):
        PianoRollNote.new(0, 120, 16, 60, 100)
    with raises(MidiEditError):
        PianoRollNote.new(0, 120, 0, 128, 100)
    with raises(MidiEditError):
        PianoRollNote.new(0, 120, 0, 60, 128)

    with raises(MidiEditError):
        generate_chord(125, ChordQuality.Major, 0, 0, 120, 0, 100, 0, budget)
    with raises(MidiEditError):
        generate_chord(
            60, ChordQuality.Major, 0, MAX_TICK - 10, 20, 0, 100, 0, budget
        )
    arp_cfg = ArpConfig(ArpDirection.Up, 1, 100, 1.0, 10, MAX_TICK - 500, None)
    with raises(MidiEditError):
        arpeggiate(valid_note, arp_cfg, budget)
    with raises(MidiEditError):
        resample_curve_uniform(
            [CurvePoint.new(0, 0.0), CurvePoint.new(100, 1.0)],
            0,
            CurveInterpolation.Linear,
            budget,
        )
    with raises(MidiEditError):
        transcribe_frames_to_notes(
            [
                AnalysisFrame(1.0, True, 440.0, 0.5),
                AnalysisFrame(0.5, True, 440.0, 0.5),
            ],
            FrameTranscriptionConfig(),
            budget,
        )

    # Hostile SMF bytes & dataclass validation
    for bad_smf in (
        b"NOPE",
        b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x00",  # PPQN 0
        b"MThd\x00\x00\x00\x06\x00\x00\x00\x02\x01\xe0",  # Format 0 w/ 2 tracks
        # missing status
        b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk\x00\x00\x00\x02\x00\x40",
        # truncated
        b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk\x00\x00\x00\x03\x00\x90\x3c",
    ):
        with raises(MidiEditError):
            parse_smf(bad_smf)
    with raises(MidiEditError):
        decode_vlq(b"\x80\x80\x80\x80\x00", 0)
    with raises(MidiEditError):
        encode_vlq(0x1000_0000)

    # Other dataclass __post_init__ checks
    for fn in (
        lambda: WorkAllocState(MAX_WORK_BUDGET + 1, 0),
        lambda: WorkAllocState(0, MAX_ALLOC_BYTES + 1),
        lambda: NotePitch("", 60, 0.0),
        lambda: TimeDivision("bad"),
        lambda: ChannelMessage("BadKind", 0),
        lambda: MidiEvent(0, "bad"),
        lambda: MidiTrack(["bad"]),  # type: ignore[list-item]
        lambda: MidiFile(
            SmfFormat.SINGLE_TRACK,
            TimeDivision.ticks_per_quarter(480),
            [MidiTrack([])],
        ),
        lambda: MidiFile(
            SmfFormat.SINGLE_TRACK, TimeDivision.ticks_per_quarter(480), []
        ),
        lambda: MpeZoneConfig(MpeZoneKind.LOWER, 16),
        lambda: MpeConfiguration(
            MpeZoneConfig(MpeZoneKind.LOWER, 8),
            MpeZoneConfig(MpeZoneKind.UPPER, 8),
        ),
        lambda: MpeMemberState(16),
        lambda: TranscriptionResult([], "not_midi_file"),  # type: ignore[arg-type]
        lambda: encode_smf("bad"),  # type: ignore[arg-type]
    ):
        with raises(MidiEditError):
            fn()


def test_round1_findings_parity() -> None:
    # Finding 1: 6M samples under 49 MB alloc cap fails closed before STFT alloc
    samples = [0.25] * 6_000_000
    alloc_budget = WorkBudget.with_limits(MAX_WORK_BUDGET, 49_000_000)
    with raises(MidiEditError) as ei:
        transcribe_audio_to_notes(
            samples, 48_000.0, AudioTranscriptionConfig(), alloc_budget
        )
    assert ei.value.limit == "MAX_ALLOC_BYTES"  # type: ignore[attr-defined]
    assert alloc_budget.spent() >= 6_000_000
    assert alloc_budget.alloc_used() >= 48_000_000

    # Sustained 192 kHz tone caps YIN window and succeeds cleanly
    sr = 192_000.0
    tone = [
        0.5 * math.sin(2.0 * math.pi * 440.0 * (i / sr)) for i in range(192_000)
    ]
    budget = WorkBudget.default_max()
    res = transcribe_audio_to_notes(
        tone, sr, AudioTranscriptionConfig(), budget
    )
    assert len(res.notes) >= 1
    assert res.notes[0].note == 69
    assert budget.spent() > len(tone) * 5

    # Finding 2: Extreme MPE bends succeed and are idempotent
    extreme = [
        PianoRollNote.with_mpe(0, 240, 1, 12, 100, -3600.0, 64, 0),
        PianoRollNote.with_mpe(240, 240, 1, 115, 100, 3600.0, 64, 0),
    ]
    tuning = TuningOutputMode.MpeShrutiMicrotonal(261.625_565_300_598_6, 48)
    for mode in (
        ScaleSnapMode.Raga(60, RagaId.Yaman, RagaDirection.Both),
        ScaleSnapMode.Western(0, WesternScale.Major),
    ):
        once = snap_notes_to_scale(extreme, mode, tuning, budget)
        twice = snap_notes_to_scale(once, mode, tuning, budget)
        assert once == twice

    # Finding 3: Pressure bleed, non-MPE bleed, and custom MPE RPN 24
    seq_press = [
        PianoRollNote.with_mpe(0, 240, 1, 60, 100, 0.0, 64, 90),
        PianoRollNote.with_mpe(240, 240, 1, 62, 100, 0.0, 64, 0),
    ]
    smf_p = notes_to_midi_file(seq_press, 480, 120.0, 48, budget)
    rec_p = midi_track_to_notes(smf_p.tracks[0], 48, budget)
    assert [r.pressure for r in rec_p] == [90, 0]

    non_mpe = [
        PianoRollNote.with_mpe(0, 240, 0, 60, 100, 50.0, 110, 42),
        PianoRollNote.with_mpe(240, 240, 0, 64, 100, 0.0, 64, 0),
    ]
    smf_nm = notes_to_midi_file(non_mpe, 480, 120.0, None, budget)
    rec_nm = midi_track_to_notes(smf_nm.tracks[0], 48, budget)
    assert abs(rec_nm[0].pitch_bend_cents - 50.0) < 0.7
    assert rec_nm[0].timbre_cc74 == 110
    assert rec_nm[0].pressure == 42
    assert rec_nm[1].pitch_bend_cents == 0.0
    assert rec_nm[1].timbre_cc74 == 64
    assert rec_nm[1].pressure == 0

    custom_mpe = [PianoRollNote.with_mpe(0, 240, 1, 60, 100, 1200.0, 64, 0)]
    smf_24 = notes_to_midi_file(custom_mpe, 480, 120.0, 24, budget)
    proc = MpeProcessor(MpeConfiguration.default_lower_15())
    for ev in smf_24.tracks[0].events:
        if ev.kind == "channel" and ev.channel_msg is not None:
            proc.process_message(ev.channel_msg)
    ch1 = proc.channel_state(1)
    semis = mpe_pitch_bend_semitones(
        ch1.pitch_bend_14, proc.config().bend_range_for_channel(1)
    )
    assert abs(semis - 12.0) < 0.01

    # Finding 4: Catmull-Rom clamped & single validation charge on resample
    knots = [
        CurvePoint.new(0, -MAX_CURVE_VALUE),
        CurvePoint.new(100, MAX_CURVE_VALUE),
        CurvePoint.new(200, MAX_CURVE_VALUE),
        CurvePoint.new(300, -MAX_CURVE_VALUE),
    ]
    interp = interpolate_curve(
        knots, [150], CurveInterpolation.CubicCatmullRom, budget
    )
    assert abs(interp[0].value) <= MAX_CURVE_VALUE

    b_resamp = WorkBudget.default_max()
    five_knots = [CurvePoint.new(i * 100, float(i) * 10.0) for i in range(5)]
    out_r = resample_curve_uniform(
        five_knots, 200, CurveInterpolation.Linear, b_resamp
    )
    assert len(out_r) == 3
    assert b_resamp.alloc_used() == 5 * 16 + 3 * 8 + 3 * 16

    # Finding 5: signed_range(U64_MAX) unbiased across 2,000 draws
    rng = SplitMix64(0x000A_0D09_0006)
    neg_count = 0
    pos_count = 0
    for _ in range(2_000):
        v = rng.signed_range(U64_MAX)
        assert v >= -((1 << 63) - 1)
        if v < 0:
            neg_count += 1
        elif v > 0:
            pos_count += 1
    assert neg_count > 800 and pos_count > 800


def test_additional_error_and_branch_coverage() -> None:
    budget = WorkBudget.default_max()
    # error.py & warrant_ops.py branches
    with raises(MidiEditError):
        budget.check_available(-1)
    with raises(MidiEditError):
        budget.check_alloc(-1)
    with raises(MidiEditError):
        budget.check_alloc(MAX_ALLOC_BYTES + 1)
    with raises(MidiEditError):
        validate_u64("x", -1)
    with raises(MidiEditError):
        validate_u64("x", U64_MAX + 1)
    with raises(MidiEditError):
        validate_tick("t", -1)
    with raises(MidiEditError):
        validate_bytes_input("not_bytes", "smf")
    with raises(MidiEditError):
        validate_bytes_input(b"\x00" * (MAX_MIDI_BYTES + 1), "smf")
    with raises(MidiEditError):
        validate_ppqn_nat(MAX_PPQN + 1)
    with raises(MidiEditError):
        validate_event_budget_nat(MAX_EVENTS, 1)
    with raises(MidiEditError):
        compute_tuplet_grid_ticks_nat(1, 1, 16, 1, 64)
    with raises(MidiEditError):
        compute_tuplet_grid_ticks_nat(480, 5, 1, 1, 1)
    with raises(MidiEditError):
        compute_tuplet_grid_ticks_nat(480, 1, 17, 1, 1)
    with raises(MidiEditError):
        compute_tuplet_grid_ticks_nat(480, 1, 1, 65, 1)
    with raises(MidiEditError):
        compute_tuplet_grid_ticks_nat(480, 1, 1, 1, 65)
    with raises(MidiEditError):
        mpe_bend_14_signed_nat(2, 0, 48)
    with raises(MidiEditError):
        rdp_step_budget_nat(MAX_EVENTS + 1, 0, 0)

    # rng.py bounds
    with raises(MidiEditError):
        SplitMix64(1).bounded_u64(-1)
    with raises(MidiEditError):
        SplitMix64(1).bounded_u64((1 << 64) + 1)

    # humanize.py bounds
    for fn in (
        lambda: HumanizeConfig(1, -1, 0, 0, True),
        lambda: HumanizeConfig(1, MAX_HUMANIZE_TIMING_TICKS + 1, 0, 0, True),
        lambda: HumanizeConfig(1, 0, 128, 0, True),
        lambda: HumanizeConfig(1, 0, 0, -1, True),
        lambda: HumanizeConfig(1, 0, 0, MAX_HUMANIZE_DURATION_TICKS + 1, True),
        lambda: humanize_notes([], "bad", budget),  # type: ignore[arg-type]
        lambda: humanize_notes(
            [PianoRollNote.new(MAX_TICK - 1, 1, 0, 60, 100)] * 8,
            HumanizeConfig(1, 100, 0, 100, True),
            budget,
        ),
    ):
        with raises(MidiEditError):
            fn()

    # quantize.py bounds
    for fn in (
        lambda: TupletRatio(65, 2),
        lambda: TupletRatio(2, 65),
        lambda: grid_ticks_checked(480, "bad"),  # type: ignore[arg-type]
        lambda: grid_ticks_checked(480, GridDivision.Quarter, "bad"),  # type: ignore[arg-type]
        lambda: quantize_tick_swung_checked(10, -1, 100, 0),
        lambda: quantize_tick_swung_checked(10, MAX_GRID_TICKS + 1, 100, 0),
        lambda: GrooveStep(MAX_GROOVE_OFFSET_TICKS + 1, 1.0, 1.0),
        lambda: GrooveTemplate(0, 0.0, 1.0, [GrooveStep.identity()]),
        lambda: GrooveTemplate(-1, 0.0, 1.0, [GrooveStep.identity()]),
        lambda: GrooveTemplate(
            MAX_GRID_TICKS + 1, 0.0, 1.0, [GrooveStep.identity()]
        ),
        lambda: GrooveTemplate(120, 0.0, 1.0, []),
        lambda: GrooveTemplate(120, 0.0, 1.0, ["bad"]),  # type: ignore[list-item]
        lambda: quantize_and_apply_groove([], 0, GrooveTemplate.straight(120)),
        lambda: quantize_and_apply_groove([], 120, "bad"),  # type: ignore[arg-type]
    ):
        with raises(MidiEditError):
            fn()

    # chord_arp.py bounds
    for fn in (
        lambda: ChordQuality("Invalid"),
        lambda: ChordQuality.Custom([]),
        lambda: ChordQuality.Custom([49]),
        lambda: generate_chord(60, "bad", 0, 0, 120, 0, 100),  # type: ignore[arg-type]
        lambda: generate_chord(60, ChordQuality.Major, -1, 0, 120, 0, 100),
        lambda: generate_chord(60, ChordQuality.Major, 3, 0, 120, 0, 100),
        lambda: generate_chord(60, ChordQuality.Major, 0, 0, 0, 0, 100),
        lambda: generate_chord(60, ChordQuality.Major, 0, 0, 120, 0, 100, -1),
        lambda: generate_chord(
            60,
            ChordQuality.Major,
            0,
            0,
            120,
            0,
            100,
            MAX_HUMANIZE_DURATION_TICKS + 1,
        ),
        lambda: ArpDirection("Bad"),
        lambda: ArpConfig("bad", 1, 120, 1.0, 4),  # type: ignore[arg-type]
        lambda: ArpConfig(ArpDirection.Up, 0, 120, 1.0, 4),
        lambda: ArpConfig(ArpDirection.Up, 1, 0, 1.0, 4),
        lambda: ArpConfig(ArpDirection.Up, 1, 120, 1.0, 0),
        lambda: arpeggiate([], ArpConfig(ArpDirection.Up, 1, 120, 1.0, 4)),
        lambda: arpeggiate(
            [PianoRollNote.new(0, 120, 0, 60, 100)], "bad"  # type: ignore[arg-type]
        ),
    ):
        with raises(MidiEditError):
            fn()

    # curve.py & transcribe.py bounds
    for fn in (
        lambda: thin_curve_rdp([], 0.1, budget),
        lambda: thin_curve_rdp(["bad"], 0.1, budget),  # type: ignore[list-item]
        lambda: interpolate_curve(
            [CurvePoint.new(0, 0.0)], [0], "bad", budget  # type: ignore[arg-type]
        ),
        lambda: rms_energy([]),
        lambda: AudioTranscriptionConfig(bpm=0.0),
        lambda: AudioTranscriptionConfig(quantize_grid_ticks=0),
        lambda: AudioTranscriptionConfig(mpe_bend_range_semitones=0),
        lambda: AudioTranscriptionConfig(scale_snap="bad"),  # type: ignore[arg-type]
        lambda: transcribe_audio_to_notes([], 16_000.0),
        lambda: transcribe_audio_to_notes([2.0e6], 16_000.0),
        lambda: transcribe_audio_to_notes([0.0], 500.0),
        lambda: transcribe_audio_to_notes([0.0], 16_000.0, "bad"),  # type: ignore[arg-type]
        lambda: transcribe_frames_to_notes(["bad"], FrameTranscriptionConfig()),  # type: ignore[list-item]
        lambda: transcribe_frames_to_notes([], "bad"),  # type: ignore[arg-type]
        lambda: mpe_pitch_bend_cents_x1000(16_384, 48),
        lambda: semitones_to_pitch_bend_14(0.0, 0),
        lambda: midi_track_to_notes("bad", 48),  # type: ignore[arg-type]
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x05\x00\x00\x00\x01\x01\xe0"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x03\x00\x01\x01\xe0"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x01\x00\x00\x01\xe0"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x01\x00"
            + (MAX_TRACKS + 1).to_bytes(2, "big")
            + b"\x01\xe0"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0BAD!"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"
            b"MTrk\x00\x00\x00\x04\x00\xFF\x2F\x00EXTRA"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"
            b"MTrk\x00\x00\x00\x06\x00\xFF\x2F\x00\x00\x00"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"
            b"MTrk\x00\x00\x00\x04\x00\x90\x3c\x40"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"
            b"MTrk\x00\x00\x00\x03\x00\x90\x80"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"
            b"MTrk\x00\x00\x00\x02\x00\xF1"
        ),
        lambda: parse_smf(
            b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"
            b"MTrk\x00\x00\x00\x05\x00\xFF\x2F\x01\x00"
        ),
        lambda: TimeDivision.smpte(-10, 4),
        lambda: TimeDivision.smpte(-24, 0),
        lambda: TimeDivision.from_u16(0x8000),
        lambda: ChannelMessage.note_on(0, 128, 64),
        lambda: ChannelMessage.pitch_bend(0, 16_384),
        lambda: MidiEvent(0, "sysex", sysex_prefix=0xF1),
        lambda: MidiEvent(0, "meta", meta_type=0x80),
        lambda: MidiEvent(0, "meta", meta_type=0x2F, data=b"\x00"),
        lambda: MidiEvent.set_tempo(0, 0),
        lambda: MidiFile(
            SmfFormat.SINGLE_TRACK,
            TimeDivision.ticks_per_quarter(480),
            [
                MidiTrack([MidiEvent.end_of_track()]),
                MidiTrack([MidiEvent.end_of_track()]),
            ],
        ),
        lambda: MidiFile(
            SmfFormat.SINGLE_TRACK,
            TimeDivision.ticks_per_quarter(480),
            [
                MidiTrack(
                    [
                        MidiEvent.end_of_track(),
                        MidiEvent.end_of_track(),
                    ]
                )
            ],
        ),
        lambda: MidiFile(
            SmfFormat.SINGLE_TRACK,
            TimeDivision.ticks_per_quarter(480),
            [MidiTrack([MidiEvent.channel(0, ChannelMessage.note_on(0, 60, 64))])],
        ),
        lambda: PianoRollNote.with_mpe(
            0, 120, 0, 60, 100, 150.0, 64, 0
        ).pitch_bend_14(1),
        lambda: MpeConfiguration.encode_mcm_messages("bad"),  # type: ignore[arg-type]
        lambda: MpeProcessor("bad"),  # type: ignore[arg-type]
    ):
        with raises(MidiEditError):
            fn()


def test_hostile_round1_f1_f7_f8_f9_f10_regressions() -> None:
    from audio_midi_editing import (
        MAX_AUDIO_SAMPLES,
        MpeZoneConfig,
        MpeZoneKind,
        canonicalize_f64,
        decode_vlq,
        detect_onsets,
        hps_pitch,
        rms_energy,
        yin_pitch,
    )

    # F1: huge int (10**400) raises MidiEditError instead of OverflowError
    with raises(MidiEditError):
        canonicalize_f64("x", 10**400)

    # F7: rms_energy, detect_onsets, yin_pitch, hps_pitch validate inputs & divisors
    from collections.abc import Sequence

    class _SeqBomb(Sequence[float]):
        def __len__(self) -> int:
            return MAX_AUDIO_SAMPLES + 1

        def __getitem__(self, idx: object) -> float:
            raise AssertionError("should not index oversized sequence")

    sig = [0.25, -0.25, 0.25, -0.25] * 64
    for bad_fn in (
        lambda: rms_energy("abc"),  # type: ignore[arg-type]
        lambda: rms_energy([True]),  # type: ignore[list-item]
        lambda: rms_energy([math.nan]),
        lambda: rms_energy([1.0e200]),
        lambda: rms_energy(_SeqBomb()),
        lambda: detect_onsets(sig, 48_000.0, hop_length=0),
        lambda: detect_onsets(sig, 48_000.0, hop_length=-1),
        lambda: detect_onsets(sig, 48_000.0, hop_length=True),  # type: ignore[arg-type]
        lambda: detect_onsets(sig, 48_000.0, n_fft=0),
        lambda: detect_onsets(sig, 48_000.0, n_fft=3),
        lambda: detect_onsets(sig, 48_000.0, min_distance_seconds=math.nan),
        lambda: yin_pitch(sig, 48_000.0, f_min=0.0),
        lambda: yin_pitch(sig, 48_000.0, f_max=0.0),
        lambda: yin_pitch(sig, 48_000.0, f_min=True),  # type: ignore[arg-type]
        lambda: yin_pitch(sig, 48_000.0, threshold=1.0),
        lambda: hps_pitch(sig, 48_000.0, num_harmonics=0),
        lambda: hps_pitch(sig, 48_000.0, num_harmonics=True),  # type: ignore[arg-type]
        lambda: hps_pitch(sig, 48_000.0, n_fft=0),
    ):
        with raises(MidiEditError):
            bad_fn()

    # F8: decode_vlq requires bytes-like input
    for bad_vlq in ("abcd", 123, [True]):
        with raises(MidiEditError):
            decode_vlq(bad_vlq, 0)  # type: ignore[arg-type]

    # F9 & F10: invalid enum ints & bool in MpeZoneConfig.contains_member
    with raises(MidiEditError):
        MidiFile(
            99,  # type: ignore[arg-type]
            TimeDivision.ticks_per_quarter(480),
            [MidiTrack([MidiEvent.end_of_track()])],
        )
    with raises(MidiEditError):
        MpeZoneConfig(99, 7)  # type: ignore[arg-type]
    with raises(MidiEditError):
        MpeZoneConfig(MpeZoneKind.LOWER, 7).contains_member(True)  # type: ignore[arg-type]


def test_hostile_round2_r2_1_r2_2_r2_3_transcribe_budget_cache_nyquist() -> None:
    from audio_midi_editing import (
        WorkBudget,
        detect_onsets,
        hps_pitch,
        yin_pitch,
    )
    from audio_midi_editing.transcribe import _PERM_CACHE, _TWIDDLE_CACHE

    # R2-1: detect_onsets rejects huge dense-hop STFT work/alloc upfront
    with raises(MidiEditError):
        detect_onsets([0.5] * 65_536, 48_000.0, hop_length=1, n_fft=1024)

    # R2-2: yin_pitch & hps_pitch charge WorkBudget + MAX_ALLOC_BYTES and do not
    # leak > _MAX_FFT_LEN entries into module-global FFT caches
    wb_yin = WorkBudget.with_limits(70_000, 600_000)
    with raises(MidiEditError):
        yin_pitch(
            [0.25, -0.25] * 32_768,
            48_000.0,
            f_min=0.1,
            f_max=2_000.0,
            budget=wb_yin,
        )
    assert wb_yin.remaining() == 0

    # Even if budget allows a large YIN FFT (> 32768), caches must stay bounded
    wb_yin_big = WorkBudget.with_limits(20_000_000, 16_000_000)
    yin_pitch(
        [0.25, -0.25] * 11_000,
        48_000.0,
        f_min=4.0,
        f_max=2_000.0,
        budget=wb_yin_big,
    )
    assert all(k <= 32_768 for k in _PERM_CACHE)
    assert all(k[0] <= 32_768 for k in _TWIDDLE_CACHE)

    wb_hps = WorkBudget.with_limits(1_100, 16_000)
    with raises(MidiEditError):
        hps_pitch(
            [0.25, -0.25] * 512,
            48_000.0,
            n_fft=32_768,
            budget=wb_hps,
        )
    assert wb_hps.remaining() == 0

    # R2-3: Nyquist upper bound enforced on f_min / f_max
    with raises(MidiEditError):
        yin_pitch([0.5] * 2_048, 8_000.0, f_min=5_000.0, f_max=90_000.0)
    with raises(MidiEditError):
        hps_pitch([0.5] * 2_048, 8_000.0, f_min=5_000.0, f_max=90_000.0)
    with raises(MidiEditError):
        yin_pitch([0.5] * 2_048, 8_000.0, f_min=100.0, f_max=4_001.0)
    with raises(MidiEditError):
        hps_pitch([0.5] * 2_048, 8_000.0, f_min=100.0, f_max=4_001.0)


def register_tests(suite: Suite) -> None:
    """Register all hostile-input regression tests with ``Suite``."""
    register_module_tests(suite, "hostile", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
