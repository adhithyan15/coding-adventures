"""Hostile-input tests for audio-time-pitch (AUD02)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_time_pitch import (
    MAX_BEAT_ANCHORS,
    MAX_CHANNELS,
    MAX_FRAME_SIZE,
    MAX_INPUT_FRAMES,
    MAX_PITCH_SEMITONES,
    MAX_SAMPLE_AMPLITUDE,
    MAX_SAMPLE_RATE_HZ,
    MAX_SEARCH_WINDOW,
    MAX_TIME_RATIO,
    MAX_WORK_BUDGET,
    MIN_PITCH_SEMITONES,
    MIN_SAMPLE_RATE_HZ,
    MIN_TIME_RATIO,
    BeatAnchor,
    PhaseVocoder,
    PhaseVocoderConfig,
    PitchShifter,
    PitchShifterConfig,
    TimePitchConfig,
    TimePitchError,
    TimePitchMode,
    TimePitchProcessor,
    WindowType,
    WorkBudget,
    WsolaConfig,
    WsolaTimeStretcher,
    beat_sync_warp,
    canonicalize_input_sample,
    canonicalize_output_sample,
    charge_work_budget,
    checked_output_frames,
    checked_output_frames_u64,
    flush_denormal,
    measure_peak_frequency_hz,
    tempo_ramp_warp,
    validate_channels,
    validate_finite_non_subnormal,
    validate_frame_size,
    validate_input_frames,
    validate_pitch_milli,
    validate_pitch_semitones,
    validate_sample_rate,
    validate_sample_rate_int,
    validate_search_window,
    validate_time_ratio,
    validate_time_ratio_milli,
    validate_transient_threshold,
    varispeed_ramp,
    varispeed_resample,
)


def test_hostile_cwe20_non_finite_subnormal_bool_and_bounds() -> None:
    for bad in (float("nan"), float("inf"), float("-inf"), True, False, "bad"):
        with raises(TimePitchError):
            validate_finite_non_subnormal("x", bad)
        with raises(TimePitchError):
            canonicalize_input_sample(bad)
        with raises(TimePitchError):
            validate_sample_rate(bad)
        with raises(TimePitchError):
            validate_time_ratio(bad)
        with raises(TimePitchError):
            validate_pitch_semitones(bad)

    for b in (True, False):
        with raises(TimePitchError):
            validate_channels(b)
        with raises(TimePitchError):
            validate_frame_size(b)
        with raises(TimePitchError):
            validate_search_window(b)
        with raises(TimePitchError):
            validate_input_frames(b)  # type: ignore[arg-type]
        with raises(TimePitchError):
            WorkBudget(b)  # type: ignore[arg-type]

    # IEEE subnormals rejected on scalar config params
    with raises(TimePitchError) as exc:
        validate_sample_rate(5.0e-324)
    assert exc.value.kind == "SubnormalInput"

    # Zero divisors / dimensions rejected
    with raises(TimePitchError) as exc:
        validate_sample_rate(0.0)
    assert exc.value.kind == "ZeroDivision"
    with raises(TimePitchError) as exc:
        validate_time_ratio(0.0)
    assert exc.value.kind == "ZeroDivision"
    with raises(TimePitchError) as exc:
        validate_channels(0)
    assert exc.value.kind == "ZeroDimension"
    with raises(TimePitchError) as exc:
        validate_frame_size(0)
    assert exc.value.kind == "ZeroDimension"

    # Out of range checks
    with raises(TimePitchError):
        validate_sample_rate(MIN_SAMPLE_RATE_HZ - 1.0)
    with raises(TimePitchError):
        validate_sample_rate(MAX_SAMPLE_RATE_HZ + 1.0)
    with raises(TimePitchError):
        validate_time_ratio(MIN_TIME_RATIO - 0.01)
    with raises(TimePitchError):
        validate_time_ratio(MAX_TIME_RATIO + 0.01)
    with raises(TimePitchError):
        validate_pitch_semitones(MIN_PITCH_SEMITONES - 0.1)
    with raises(TimePitchError):
        validate_pitch_semitones(MAX_PITCH_SEMITONES + 0.1)
    with raises(TimePitchError):
        validate_frame_size(48)
    with raises(TimePitchError):
        validate_frame_size(100)
    with raises(TimePitchError):
        validate_transient_threshold(0.5)
    with raises(TimePitchError):
        validate_transient_threshold(25.0)
    with raises(TimePitchError):
        canonicalize_input_sample(MAX_SAMPLE_AMPLITUDE + 1.0)
    with raises(TimePitchError):
        canonicalize_output_sample(float("nan"))
    assert canonicalize_output_sample(1.0e9) == MAX_SAMPLE_AMPLITUDE
    assert math.copysign(1.0, flush_denormal(-0.0)) == 1.0
    assert flush_denormal(1.0e-31) == 0.0


def test_hostile_cwe400_limits_budget_and_atomic_rollback() -> None:
    with raises(TimePitchError) as exc:
        validate_channels(MAX_CHANNELS + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(TimePitchError) as exc:
        validate_frame_size(MAX_FRAME_SIZE * 2)
    assert exc.value.kind == "LimitExceeded"
    with raises(TimePitchError) as exc:
        validate_search_window(MAX_SEARCH_WINDOW + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(TimePitchError) as exc:
        validate_input_frames(MAX_INPUT_FRAMES + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(TimePitchError) as exc:
        checked_output_frames(MAX_INPUT_FRAMES, 4.0)
    # 1_048_576 * 4 + 4 > MAX_OUTPUT_FRAMES
    assert exc.value.kind == "LimitExceeded"

    # WorkBudget direct charge without rollback on error
    wb = WorkBudget(100)
    assert wb.limit() == 100
    wb.charge(40)
    assert wb.remaining() == 60
    with raises(TimePitchError) as exc:
        wb.charge(61)
    assert exc.value.kind == "LimitExceeded"
    assert wb.remaining() == 0
    # Minting / bool / NaN poisoning fail closed (Finding 4)
    wb2 = WorkBudget(10)
    with raises(TimePitchError):
        wb2.charge(-1_000_000)
    with raises(TimePitchError):
        wb2.charge(True)
    with raises(TimePitchError):
        wb2.charge(float("nan"))  # type: ignore[arg-type]
    assert wb2.remaining() == 10
    assert MAX_WORK_BUDGET == 268_435_456

    # Atomic rollback on WsolaTimeStretcher & PhaseVocoder
    wsola = WsolaTimeStretcher(
        WsolaConfig(channels=2, frame_size=128, search_window=32)
    )
    wsola.process([0.1, -0.1] * 200)
    in_before = wsola.total_in_frames()
    out_before = wsola.total_out_frames()
    with raises(TimePitchError) as exc:
        wsola.process([0.1, float("nan"), 0.2, 0.3])
    assert exc.value.kind == "NonFiniteInput"
    assert wsola.total_in_frames() == in_before
    assert wsola.total_out_frames() == out_before
    with raises(TimePitchError) as exc:
        wsola.process([0.1, 0.2, 0.3])  # shape mismatch
    assert exc.value.kind == "ShapeMismatch"
    assert wsola.total_in_frames() == in_before
    with raises(TimePitchError):
        wsola.set_time_ratio(99.0)
    assert wsola.config().time_ratio == 1.0

    pv = PhaseVocoder(PhaseVocoderConfig(channels=2, frame_size=128))
    pv.process([0.1, -0.1] * 200)
    pv_in = pv.total_in_frames()
    with raises(TimePitchError):
        pv.process([0.1])
    assert pv.total_in_frames() == pv_in
    with raises(TimePitchError):
        pv.process([0.1, float("inf")])
    assert pv.total_in_frames() == pv_in
    with raises(TimePitchError):
        pv.set_pitch_semitones(30.0)
    assert pv.config().pitch_semitones == 0.0


def test_hostile_config_wav_warp_and_warrant_errors() -> None:
    # WSOLA mode rejects non-zero pitch
    with raises(TimePitchError):
        TimePitchConfig(mode=TimePitchMode.WSOLA, pitch_semitones=2.0).validate()
    with raises(TimePitchError):
        TimePitchConfig(mode="bad").validate()  # type: ignore[arg-type]
    with raises(TimePitchError):
        TimePitchConfig(window="bad").validate()  # type: ignore[arg-type]
    with raises(TimePitchError):
        PhaseVocoderConfig(cepstral_order=2).validate()
    with raises(TimePitchError):
        PhaseVocoderConfig(phase_locking="yes").validate()  # type: ignore[arg-type]
    with raises(TimePitchError):
        WsolaTimeStretcher("bad")  # type: ignore[arg-type]
    with raises(TimePitchError):
        PhaseVocoder("bad")  # type: ignore[arg-type]
    with raises(TimePitchError):
        PitchShifter("bad")  # type: ignore[arg-type]
    with raises(TimePitchError):
        TimePitchProcessor("bad")  # type: ignore[arg-type]

    # WAV pre-validation errors
    with raises(TimePitchError) as exc:
        TimePitchProcessor.render_offline_wav(TimePitchConfig(), [])
    assert exc.value.kind == "PcmExportError"
    with raises(TimePitchError) as exc:
        TimePitchProcessor.render_offline_wav(TimePitchConfig(channels=9), [0.1] * 18)
    assert exc.value.kind == "PcmExportError"
    with raises(TimePitchError) as exc:
        TimePitchProcessor.render_offline_wav(
            TimePitchConfig(sample_rate_hz=200_000.0), [0.1] * 16
        )
    assert exc.value.kind == "PcmExportError"
    with raises(TimePitchError) as exc:
        TimePitchProcessor.render_offline_wav(
            TimePitchConfig(sample_rate_hz=48_000.5), [0.1] * 16
        )
    assert exc.value.kind == "PcmExportError"

    with raises(TimePitchError):
        TimePitchConfig(
            mode=TimePitchMode.WSOLA,
            phase_locking="evil",  # type: ignore[arg-type]
        ).validate()
    with raises(TimePitchError):
        TimePitchConfig(
            mode=TimePitchMode.WSOLA,
            transient_reset=123,  # type: ignore[arg-type]
        ).validate()
    with raises(TimePitchError):
        TimePitchConfig(
            mode=TimePitchMode.WSOLA,
            formant_preserving="bad",  # type: ignore[arg-type]
        ).validate()
    with raises(TimePitchError):
        TimePitchConfig(
            mode=TimePitchMode.WSOLA, cepstral_order=-999
        ).validate()
    with raises(TimePitchError):
        PitchShifterConfig(cepstral_order=2).validate()
    with raises(TimePitchError):
        BeatAnchor(-1, 0)
    with raises(TimePitchError):
        BeatAnchor(True, 0)  # type: ignore[arg-type]
    with raises(TimePitchError):
        beat_sync_warp([0.1] * 100, 1, [BeatAnchor(0, 0)])
    with raises(TimePitchError):
        beat_sync_warp([0.0] * 100, 1, "bad")  # type: ignore[arg-type]
    with raises(TimePitchError) as exc:
        beat_sync_warp(
            [0.0] * 100, 1, [BeatAnchor(150, 100), BeatAnchor(100, 100)]
        )
    assert exc.value.kind == "OutOfRange"
    with raises(TimePitchError) as exc:
        many = [BeatAnchor(i, i) for i in range(MAX_BEAT_ANCHORS + 1)]
        beat_sync_warp([0.0] * (MAX_BEAT_ANCHORS + 10), 1, many)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BEAT_ANCHORS"
    with raises(TimePitchError):
        beat_sync_warp(
            [0.1] * 100,
            1,
            [BeatAnchor(1, 0), BeatAnchor(100, 100)],
        )
    with raises(TimePitchError):
        beat_sync_warp(
            [0.1] * 100,
            1,
            [BeatAnchor(0, 0), BeatAnchor(50, 50), BeatAnchor(40, 80)],
        )
    with raises(TimePitchError):
        beat_sync_warp(
            [0.1] * 100,
            1,
            [BeatAnchor(0, 0), BeatAnchor(100, 500)],  # ratio 5.0 > 4.0
        )
    assert varispeed_resample([], 1, 1.0) == []
    assert varispeed_ramp([], 1, 1.0, 1.5) == []
    assert tempo_ramp_warp([], 1, 1.0, 1.5) == []
    assert beat_sync_warp([], 1, [BeatAnchor(0, 0), BeatAnchor(0, 0)]) == []

    # measure_peak_frequency_hz errors
    with raises(TimePitchError):
        measure_peak_frequency_hz([0.1] * 32, 48_000.0, 64)

    # Warrant integer helpers
    with raises(TimePitchError):
        validate_sample_rate_int(0)
    with raises(TimePitchError):
        validate_sample_rate_int(100)
    with raises(TimePitchError):
        validate_time_ratio_milli(0)
    with raises(TimePitchError):
        validate_time_ratio_milli(100)
    with raises(TimePitchError):
        validate_pitch_milli(30_000)
    with raises(TimePitchError):
        checked_output_frames_u64(100, 0)
    with raises(TimePitchError):
        checked_output_frames_u64(100, 5_000)
    with raises(TimePitchError):
        charge_work_budget(10, 11)
    assert WindowType.HANN.value == "Hann"
    assert PitchShifterConfig().channels == 1

    # Additional branch coverage for empty/edge inputs & error types
    assert WsolaTimeStretcher.render_offline(WsolaConfig(), []) == []
    assert PhaseVocoder.render_offline(PhaseVocoderConfig(), []) == []
    w_empty = WsolaTimeStretcher(WsolaConfig(frame_size=128, search_window=32))
    assert w_empty.process([]) == []
    pv_empty = PhaseVocoder(PhaseVocoderConfig(frame_size=128))
    assert pv_empty.process([]) == []
    assert pv_empty.flush() == []
    # Short input forcing OLA tail drain on flush
    assert len(
        WsolaTimeStretcher.render_offline(
            WsolaConfig(frame_size=128, search_window=32, time_ratio=2.0),
            [0.0] * 32,
        )
    ) == 64
    assert len(
        PhaseVocoder.render_offline(
            PhaseVocoderConfig(frame_size=128, time_ratio=2.0), [0.0] * 32
        )
    ) == 64
    # Dynamic pitch switch from non-zero -> 0.0 during streaming
    pv_dyn = PhaseVocoder(PhaseVocoderConfig(frame_size=128, pitch_semitones=4.0))
    _ = pv_dyn.process([0.2] * 300)
    pv_dyn.set_time_ratio(1.2)
    pv_dyn.set_pitch_semitones(0.0)
    _ = pv_dyn.process([0.2] * 300)
    _ = pv_dyn.flush()
    # Non-sequence inputs
    with raises(TimePitchError):
        WsolaTimeStretcher.render_offline(WsolaConfig(), "bad")  # type: ignore[arg-type]
    with raises(TimePitchError):
        PhaseVocoder.render_offline(PhaseVocoderConfig(), "bad")  # type: ignore[arg-type]
    with raises(TimePitchError):
        w_empty.process("bad")  # type: ignore[arg-type]
    with raises(TimePitchError):
        pv_empty.process("bad")  # type: ignore[arg-type]
    with raises(TimePitchError):
        measure_peak_frequency_hz("bad", 48_000.0, 64)  # type: ignore[arg-type]
    with raises(TimePitchError):
        measure_peak_frequency_hz([0.1] * (MAX_INPUT_FRAMES + 1), 48_000.0, 64)
    # OverflowError in float conversion
    with raises(TimePitchError):
        validate_finite_non_subnormal("x", 10**400)
    assert WsolaTimeStretcher.render_offline(
        WsolaConfig(frame_size=64, search_window=0, time_ratio=1.0), [0.1] * 256
    )
    # Offline WAV shape mismatch
    with raises(TimePitchError):
        TimePitchProcessor.render_offline_wav(
            TimePitchConfig(channels=2), [0.1, 0.2, 0.3]
        )


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests."""
    register_module_tests(suite, "hostile_inputs", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
