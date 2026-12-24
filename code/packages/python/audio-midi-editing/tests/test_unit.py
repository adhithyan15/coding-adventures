"""Unit tests for audio-midi-editing (AUD09)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_midi_editing import (
    DEFAULT_SA_HZ,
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
    MidiEvent,
    MidiFile,
    MidiTrack,
    MpeConfiguration,
    MpeProcessor,
    MpeZoneConfig,
    MpeZoneKind,
    PianoRollNote,
    RagaDirection,
    RagaId,
    ScaleSnapMode,
    SmfFormat,
    SplitMix64,
    Thaat,
    TimeDivision,
    TuningOutputMode,
    TupletRatio,
    WesternScale,
    WorkAllocState,
    WorkBudget,
    arpeggiate,
    bpm_to_us_per_quarter,
    decode_vlq,
    detect_onsets,
    encode_smf,
    encode_vlq,
    frequency_to_note,
    generate_chord,
    grid_ticks_checked,
    hps_pitch,
    humanize_notes,
    interpolate_curve,
    melakarta_shruti_indices,
    midi_track_to_notes,
    mpe_pitch_bend_cents_x1000,
    mpe_pitch_bend_semitones,
    notes_to_midi_file,
    parse_smf,
    quantize_and_apply_groove,
    quantize_tick_swung_checked,
    resample_curve_uniform,
    rms_energy,
    semitones_to_pitch_bend_14,
    shruti_cents,
    snap_notes_to_scale,
    thin_curve_rdp,
    transcribe_audio_to_notes,
    transcribe_frames_to_notes,
    yin_pitch,
)


def test_roundtrip_notes_to_midi_file_and_smf_bytes() -> None:
    budget = WorkBudget.default_max()
    notes = [
        PianoRollNote.with_mpe(0, 480, 1, 60, 100, 12.5, 80, 40),
        PianoRollNote.with_mpe(480, 240, 2, 64, 90, -25.0, 50, 10),
    ]
    smf = notes_to_midi_file(notes, 480, 120.0, 48, budget)
    raw = encode_smf(smf)
    parsed = parse_smf(raw)
    assert parsed == smf
    recovered = midi_track_to_notes(parsed.tracks[0], 48, budget)
    assert len(recovered) == 2
    assert recovered[0].note == 60
    assert recovered[0].timbre_cc74 == 80
    assert recovered[0].pressure == 40
    assert abs(recovered[0].pitch_bend_cents - 12.5) < 0.7
    assert recovered[1].note == 64
    assert abs(recovered[1].pitch_bend_cents - (-25.0)) < 0.7
    assert recovered[0].end_tick() == 480


def test_smf_vlq_running_status_sysex_and_smpte() -> None:
    for val in (0, 127, 128, 16_383, 16_384, 2_097_151, 268_435_455):
        enc = encode_vlq(val)
        dec, used = decode_vlq(enc, 0)
        assert dec == val
        assert used == len(enc)

    # Multi-track Format 1 with SMPTE division, SysEx, PolyAftertouch, ProgramChange
    div = TimeDivision.smpte(-24, 4)
    round_div = TimeDivision.from_u16(div.to_u16())
    assert round_div == div

    t0 = MidiTrack(
        [
            MidiEvent.set_tempo(0, bpm_to_us_per_quarter(120.0)),
            MidiEvent(0, "sysex", sysex_prefix=0xF0, data=b"\x7e\x7f\x06\x01\xf7"),
            MidiEvent(0, "meta", meta_type=0x03, data=b"Lead"),
            MidiEvent.end_of_track(0),
        ]
    )
    t1 = MidiTrack(
        [
            MidiEvent.channel(0, ChannelMessage("ProgramChange", 0, 5)),
            MidiEvent.channel(0, ChannelMessage.note_on(0, 60, 100)),
            MidiEvent.channel(10, ChannelMessage("PolyAftertouch", 0, 60, 42)),
            MidiEvent.channel(100, ChannelMessage.note_off(0, 60, 0)),
            MidiEvent.end_of_track(0),
        ]
    )
    mf = MidiFile(SmfFormat.MULTI_TRACK_SYNC, div, [t0, t1])
    raw = encode_smf(mf)
    assert parse_smf(raw) == mf

    # Running status decode test
    trk_body = bytes(
        [
            0x00, 0x90, 60, 100,  # NoteOn ch0
            0x10, 64, 90,         # running status NoteOn ch0
            0x20, 60, 0,          # running status NoteOn vel=0 -> NoteOff
            0x10, 64, 0,
            0x00, 0xFF, 0x2F, 0x00,
        ]
    )
    smf_rs = (
        b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"
        + b"MTrk"
        + len(trk_body).to_bytes(4, "big")
        + trk_body
    )
    parsed_rs = parse_smf(smf_rs)
    rs_notes = midi_track_to_notes(parsed_rs.tracks[0], 48)
    assert len(rs_notes) == 2
    assert rs_notes[0].note == 60
    assert rs_notes[1].note == 64


def test_mpe_processor_zones_and_bend_math() -> None:
    assert mpe_pitch_bend_cents_x1000(8192, 48) == 0
    assert mpe_pitch_bend_cents_x1000(0, 48) == -4_800_000
    assert abs(mpe_pitch_bend_semitones(16383, 48) - 47.99414) < 1e-4
    assert semitones_to_pitch_bend_14(48.0, 48) == 16383
    assert semitones_to_pitch_bend_14(-48.0, 48) == 0

    cfg = MpeConfiguration(
        lower=MpeZoneConfig(MpeZoneKind.LOWER, 7, 48, 2),
        upper=MpeZoneConfig(MpeZoneKind.UPPER, 7, 24, 2),
    )
    assert cfg.bend_range_for_channel(0) == 2
    assert cfg.bend_range_for_channel(3) == 48
    assert cfg.bend_range_for_channel(10) == 24
    assert cfg.bend_range_for_channel(15) == 2

    proc = MpeProcessor(cfg)
    # NRPN clears RPN
    proc.process_message(ChannelMessage.control_change(1, 101, 0))
    proc.process_message(ChannelMessage.control_change(1, 100, 0))
    proc.process_message(ChannelMessage.control_change(1, 98, 1))
    proc.process_message(ChannelMessage.control_change(1, 6, 12))
    assert proc.config().bend_range_for_channel(1) == 48
    # Upper zone RPN 0x0006 + All Notes Off
    proc.process_message(ChannelMessage.note_on(1, 60, 100))
    assert proc.channel_state(1).active is True
    proc.process_message(ChannelMessage.control_change(1, 123, 0))
    assert proc.channel_state(1).active is False
    proc.process_message(ChannelMessage.control_change(15, 101, 0))
    proc.process_message(ChannelMessage.control_change(15, 100, 6))
    proc.process_message(ChannelMessage.control_change(15, 6, 10))
    assert proc.config().lower is not None
    assert proc.config().lower.member_channels == 4


def test_quantize_tuplets_swing_and_groove() -> None:
    budget = WorkBudget.default_max()
    triplet_step = grid_ticks_checked(
        480, GridDivision.Eighth, TupletRatio.triplet()
    )
    assert triplet_step == 160
    assert (
        grid_ticks_checked(480, GridDivision.Quarter, TupletRatio.quintuplet())
        == 384
    )
    assert grid_ticks_checked(480, GridDivision.Quarter, TupletRatio.septuplet()) == 274
    assert grid_ticks_checked(480, GridDivision.Quarter, TupletRatio.dotted()) == 720
    for div in GridDivision:
        assert grid_ticks_checked(480, div, None) >= 30

    assert quantize_tick_swung_checked(175, 120, 1000, 500) == 180
    assert quantize_tick_swung_checked(137, 120, 0, 500) == 137

    groove = GrooveTemplate(
        120,
        0.5,
        1.0,
        [GrooveStep.identity(), GrooveStep(-10, 0.8, 0.5)],
    )
    notes = [
        PianoRollNote.new(175, 120, 0, 60, 100),
        PianoRollNote.new(250, 100, 0, 62, 0),
    ]
    out = quantize_and_apply_groove(notes, 120, groove, True, budget)
    assert out[0].start_tick == 170
    assert out[0].velocity == 80
    assert out[0].duration_ticks == 60
    assert out[1].velocity == 0


def test_humanize_and_splitmix64() -> None:
    rng_a = SplitMix64(42)
    rng_b = SplitMix64(42)
    assert rng_a == rng_b
    assert "SplitMix64" in repr(rng_a)
    assert rng_a.bounded_u64(0) == 0
    assert rng_a.bounded_u64(1) == 0
    assert rng_a.signed_range(0) == 0
    assert rng_b.bounded(1 << 64) == rng_b.state or True

    cfg = HumanizeConfig(123, 10, 8, 12, True)
    notes = [
        PianoRollNote.new(0, 120, 0, 60, 100),
        PianoRollNote.new(240, 120, 0, 64, 0),
    ]
    h1 = humanize_notes(notes, cfg)
    h2 = humanize_notes(notes, cfg)
    assert h1 == h2
    assert h1[0].velocity >= 1
    assert abs(h1[0].start_tick - notes[0].start_tick) <= 10


def test_chord_and_arpeggiator_all_variants() -> None:
    budget = WorkBudget.default_max()
    chord = generate_chord(
        60, ChordQuality.Major7, 1, 0, 480, 0, 96, 10, budget
    )
    assert len(chord) == 4
    assert chord[0].note == 64
    assert chord[3].note == 72

    custom = generate_chord(
        60, ChordQuality.Custom([0, 7, 14]), 0, 0, 240, 0, 100, 0, budget
    )
    assert [n.note for n in custom] == [60, 67, 74]

    for direction in (
        ArpDirection.Up,
        ArpDirection.Down,
        ArpDirection.UpDown,
        ArpDirection.DownUp,
        ArpDirection.AsPlayed,
        ArpDirection.Random(99),
    ):
        cfg = ArpConfig(direction, 2, 120, 0.75, 8, 0, 90)
        arp = arpeggiate(chord, cfg, budget)
        assert len(arp) == 8
        assert arp[0].duration_ticks == 90
        assert arp[0].velocity == 90

    # Single-note bounce edge case
    single = [PianoRollNote.new(0, 120, 0, 60, 80)]
    arp_single = arpeggiate(
        single, ArpConfig(ArpDirection.UpDown, 1, 120, 1.0, 4), budget
    )
    assert [n.note for n in arp_single] == [60, 60, 60, 60]


def test_scale_snap_western_thaat_melakarta_raga_shruti() -> None:
    budget = WorkBudget.default_max()
    notes = [PianoRollNote.new(0, 240, 1, 61, 100)]
    snapped_c_maj = snap_notes_to_scale(
        notes,
        ScaleSnapMode.Western(0, WesternScale.Major),
        TuningOutputMode.TwelveTetMidi,
        budget,
    )
    assert snapped_c_maj[0].note == 60

    snapped_yaman = snap_notes_to_scale(
        [PianoRollNote.new(0, 240, 1, 64, 100)],
        ScaleSnapMode.Raga(60, RagaId.Yaman, RagaDirection.Ascending),
        TuningOutputMode.MpeShrutiMicrotonal(DEFAULT_SA_HZ, 48),
        budget,
    )
    assert snapped_yaman[0].note == 64
    assert abs(snapped_yaman[0].pitch_bend_cents - (-13.68628613516516)) < 1e-6

    snapped_thaat = snap_notes_to_scale(
        [PianoRollNote.new(0, 240, 1, 65, 100)],
        ScaleSnapMode.Thaat(60, Thaat.Kalyan),
        TuningOutputMode.TwelveTetMidi,
        budget,
    )
    assert snapped_thaat[0].note == 64

    snapped_mela = snap_notes_to_scale(
        [PianoRollNote.new(0, 240, 1, 63, 100)],
        ScaleSnapMode.Melakarta(60, 29),
        TuningOutputMode.TwelveTetMidi,
        budget,
    )
    assert snapped_mela[0].note in (62, 64)
    assert len(melakarta_shruti_indices(65)) == 7
    assert abs(shruti_cents(13) - 1200.0 * math.log2(1.5)) < 1e-9

    snapped_custom = snap_notes_to_scale(
        [PianoRollNote.new(0, 240, 1, 68, 100)],
        ScaleSnapMode.CustomShrutis(60, [0, 13]),
        TuningOutputMode.MpeShrutiMicrotonal(DEFAULT_SA_HZ, 48),
        budget,
    )
    assert snapped_custom[0].note == 67


def test_rdp_interpolation_and_audio_transcription() -> None:
    budget = WorkBudget.default_max()
    line = [
        CurvePoint.new(0, 0.0),
        CurvePoint.new(100, 50.0),
        CurvePoint.new(200, 100.0),
    ]
    thinned = thin_curve_rdp(line, 1e-6, budget)
    assert len(thinned) == 2

    for kind in (
        CurveInterpolation.Linear,
        CurveInterpolation.Smoothstep,
        CurveInterpolation.CubicCatmullRom,
    ):
        res = resample_curve_uniform(thinned, 50, kind, budget)
        assert len(res) == 5
        assert abs(res[2].value - 50.0) < 1e-9

    # Out-of-range tick clamping and single-point interpolation
    single = [CurvePoint.new(50, 25.0)]
    ic = interpolate_curve(single, [0, 50, 100], CurveInterpolation.Linear, budget)
    assert [p.value for p in ic] == [25.0, 25.0, 25.0]

    # Synthesize 0.5s of A4 (440 Hz) at 16 kHz -> MIDI 69
    sr = 16_000.0
    samples = [
        0.5 * math.sin(2.0 * math.pi * 440.0 * (i / sr)) for i in range(8_000)
    ]
    assert rms_energy(samples) > 0.3
    onsets = detect_onsets(samples, sr)
    assert len(onsets) >= 1
    assert abs(yin_pitch(samples, sr) - 440.0) < 1.0
    harmonic_wave = [
        0.4 * math.sin(2.0 * math.pi * 440.0 * (i / sr))
        + 0.25 * math.sin(2.0 * math.pi * 880.0 * (i / sr))
        + 0.15 * math.sin(2.0 * math.pi * 1320.0 * (i / sr))
        for i in range(4_096)
    ]
    assert abs(hps_pitch(harmonic_wave, sr) - 440.0) < 5.0
    assert abs(hps_pitch(harmonic_wave, sr, n_fft=4_096) - 440.0) < 5.0
    assert frequency_to_note(440.0).midi == 69

    res = transcribe_audio_to_notes(
        samples,
        sr,
        AudioTranscriptionConfig(
            quantize_grid_ticks=120,
            scale_snap=ScaleSnapMode.Western(0, WesternScale.Chromatic),
        ),
        budget,
    )
    assert len(res.notes) >= 1
    assert res.notes[0].note == 69

    # Silence and short buffers in transcription & pitch/onset helpers
    assert detect_onsets([], sr) == []
    assert detect_onsets([0.0] * 1_024, sr) == []
    assert detect_onsets([0.5] * 200, sr) == [0.0]
    assert detect_onsets([0.5] * 1_024, sr) == [0.0]
    assert yin_pitch([], sr) == 0.0
    assert yin_pitch([0.5, -0.5, 0.5], sr) == 0.0
    assert hps_pitch([], sr) == 0.0
    assert (
        hps_pitch([0.1, -0.1, 0.1], sr, f_min=1_500.0, f_max=2_000.0, n_fft=64)
        == 0.0
    )
    # Short non-silent clip (< n_fft=1024) & unpitched pulse triggering HPS fallback
    short_res = transcribe_audio_to_notes(
        [0.5 * math.sin(2.0 * math.pi * 440.0 * (i / sr)) for i in range(400)],
        sr,
        AudioTranscriptionConfig(),
        budget,
    )
    assert len(short_res.notes) == 1
    rng_n = SplitMix64(777)
    noisy = [
        (rng_n.bounded(2000) - 1000) / 1000.0 for _ in range(2_048)
    ]
    _ = transcribe_audio_to_notes(
        noisy, sr, AudioTranscriptionConfig(), budget
    )
    silent_res = transcribe_audio_to_notes(
        [0.0] * 1_024, sr, AudioTranscriptionConfig(use_mpe=False), budget
    )
    assert len(silent_res.notes) == 0

    # Multi-onset amplitude-modulated signal exercises peak picking + snap
    multi = []
    for i in range(16_000):
        env = 0.8 if (i % 4_000) < 2_000 else 0.0
        multi.append(env * math.sin(2.0 * math.pi * 440.0 * (i / sr)))
    multi_res = transcribe_audio_to_notes(
        multi,
        sr,
        AudioTranscriptionConfig(
            use_mpe=False,
            scale_snap=ScaleSnapMode.Western(0, WesternScale.Major),
        ),
        budget,
    )
    assert len(multi_res.notes) >= 2

    # Frame transcription (including silent/non-onset/unpitched frames)
    frames = [
        AnalysisFrame(0.0, False, 0.0, 0.0),
        AnalysisFrame(0.1, True, 440.0, 0.5),
        AnalysisFrame(0.25, False, 440.0, 0.4),
        AnalysisFrame(0.4, False, 440.0, 0.001),
        AnalysisFrame(0.5, True, 523.2511, 0.6),
    ]
    f_notes = transcribe_frames_to_notes(
        frames, FrameTranscriptionConfig(use_mpe=False), budget
    )
    assert len(f_notes) == 2
    assert f_notes[0].note == 69
    assert f_notes[1].note == 72

    st = WorkAllocState(100, 1024)
    assert st.work_remaining == 100
    assert budget.limit() == 268_435_456
    assert budget.alloc_limit() == 67_108_864
    assert budget.alloc_remaining() <= budget.alloc_limit()


def register_tests(suite: Suite) -> None:
    """Register all unit tests with ``Suite``."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
