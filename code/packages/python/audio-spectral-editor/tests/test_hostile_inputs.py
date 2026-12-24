"""Zero-CVE hostile-input & atomic-rollback tests for audio-spectral-editor (AUD04)."""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_spectral_editor import (
    COLA_NORM_FLOOR,
    MAX_CHANNELS,
    MAX_CLIP_THRESHOLD,
    MAX_FEATHER_BINS,
    MAX_FEATHER_FRAMES,
    MAX_FFT_SIZE,
    MAX_GAIN_DB,
    MAX_HPSS_KERNEL,
    MAX_INPUT_FRAMES,
    MAX_LUFS,
    MAX_MASKS,
    MAX_OUTPUT_FRAMES,
    MAX_SAMPLE_AMPLITUDE,
    MAX_SAMPLE_RATE_HZ,
    MAX_SPOT_RADIUS,
    MAX_TRUE_PEAK_DBTP,
    MIN_CLIP_THRESHOLD,
    MIN_GAIN_DB,
    MIN_LUFS,
    MIN_SAMPLE_RATE_HZ,
    MIN_TRUE_PEAK_DBTP,
    SUBNORMAL_THRESHOLD,
    AudioRegion,
    BiquadCoeffs,
    ChannelWeights,
    ClipRegion,
    KWeightingFilter,
    LoudnessConfig,
    LoudnessReport,
    OnsetConfig,
    SpectralConfig,
    SpectralEditorError,
    SpectralMask,
    SpectralRegion,
    SpectralSpotHeal,
    TruncateSilenceConfig,
    WorkBudget,
    apply_spectral_masks,
    apply_spectral_masks_block,
    apply_spectral_masks_block_inplace,
    apply_spectral_masks_block_with_budget,
    apply_spectral_masks_with_budget,
    apply_spot_heal_with_budget,
    canonicalize_sample,
    canonicalize_scalar,
    charge_work_budget,
    finalize_biquad,
    find_clipping_mono,
    find_onsets,
    find_onsets_with_budget,
    find_silence,
    find_silence_mono,
    find_silence_with_budget,
    find_sound,
    flush_denormal_unchecked,
    flush_subnormal_abs,
    hpss,
    measure_loudness,
    measure_loudness_with_budget,
    measure_true_peak_4x,
    normalize_lufs,
    normalize_lufs_inplace,
    normalize_lufs_with_budget,
    phase_correlation,
    phase_correlation_with_budget,
    resolve_channel_weights,
    spectral_freeze,
    spectral_morph,
    truncate_silence,
    truncate_silence_mono,
    truncate_silence_with_budget,
    validate_channels,
    validate_clip_threshold_milli,
    validate_feather_bins,
    validate_feather_frames,
    validate_input_frames,
    validate_mask_count,
    validate_mask_gain_cdb,
    validate_min_run,
    validate_output_frames,
    validate_sample_rate,
    validate_sample_rate_int,
    validate_spectral_region_frames,
    validate_spot_radius,
    verify_biquad_poles,
)
from audio_spectral_editor._fft import irfft_scalar, rfft_scalar
from audio_spectral_editor.error import (
    BiquadState,
    finish_output_sample,
    validate_budget_arg,
    validate_mutable_audio_block_with_budget,
    write_back_inplace,
)


class _HugeSeq(Sequence[float]):
    def __init__(self, n: int) -> None:
        self._n = n

    def __len__(self) -> int:
        return self._n

    def __getitem__(self, idx: int | slice) -> float:  # type: ignore[override]
        raise AssertionError("should never iterate huge sequence")


class _RejectFloatWrite(MutableSequence[float]):
    def __init__(self, items: list[float]) -> None:
        self._items = items

    def __len__(self) -> int:
        return len(self._items)

    def __getitem__(self, idx: int | slice) -> float:  # type: ignore[override]
        return self._items[idx]  # type: ignore[return-value]

    def __setitem__(self, idx: int | slice, val: object) -> None:
        raise TypeError("reject float write")

    def __delitem__(self, idx: int | slice) -> None:
        del self._items[idx]  # type: ignore[arg-type]

    def insert(self, idx: int, val: float) -> None:
        self._items.insert(idx, val)


def test_hostile_cwe20_non_finite_bool_subnormal_and_amplitude_rejected() -> None:
    for bad in (float("nan"), float("inf"), float("-inf"), True, False, "bad"):
        with raises(SpectralEditorError) as exc:
            canonicalize_sample("s", bad)
        assert exc.value.kind == "NonFiniteInput"
        with raises(SpectralEditorError) as exc:
            canonicalize_scalar("s", bad)
        assert exc.value.kind == "NonFiniteInput"
        with raises(SpectralEditorError):
            validate_sample_rate(bad)

    for bad_f in (float("nan"), float("inf"), float("-inf")):
        with raises(SpectralEditorError) as exc:
            SpectralRegion.new(0, 100, 100.0, 1000.0, 0, 0, bad_f)
        assert exc.value.field == "sample_rate_hz"
        with raises(SpectralEditorError) as exc:
            SpectralRegion.new(0, 100, bad_f, 1000.0, 0, 0, 48_000.0)
        assert exc.value.field == "low_hz"
        with raises(SpectralEditorError) as exc:
            SpectralRegion.new(0, 100, 100.0, bad_f, 0, 0, 48_000.0)
        assert exc.value.field == "high_hz"
        valid_reg = SpectralRegion.new(0, 100, 100.0, 1000.0, 0, 0, 48_000.0)
        with raises(SpectralEditorError) as exc:
            SpectralMask.new(valid_reg, bad_f)
        assert exc.value.field == "gain_db"
        with raises(SpectralEditorError) as exc:
            SpectralSpotHeal.new(valid_reg, 2, bad_f)
        assert exc.value.field == "strength"
        with raises(SpectralEditorError):
            find_silence_mono([0.0, bad_f], 48_000.0, -40.0, 10.0)
        with raises(SpectralEditorError):
            find_silence_mono([0.0] * 128, 48_000.0, bad_f, 10.0)
        with raises(SpectralEditorError):
            find_clipping_mono([0.0, bad_f], 0.9, 1)
        with raises(SpectralEditorError):
            phase_correlation([0.1, bad_f], [0.1, 0.2])
        with raises(SpectralEditorError):
            measure_loudness([[0.1, bad_f]], LoudnessConfig())
        with raises(SpectralEditorError):
            normalize_lufs([[0.1, 0.2]], LoudnessConfig(), bad_f, -1.0)
        with raises(SpectralEditorError):
            normalize_lufs([[0.1, 0.2]], LoudnessConfig(), -14.0, bad_f)

    # Reject bool where int is expected
    for b in (True, False):
        with raises(SpectralEditorError):
            validate_channels(b)
        with raises(SpectralEditorError):
            validate_spot_radius(b)
        with raises(SpectralEditorError):
            WorkBudget(b)  # type: ignore[arg-type]
        with raises(SpectralEditorError):
            KWeightingFilter(48_000.0, b)  # type: ignore[arg-type]

    # Excessive sample magnitude rejected everywhere
    too_loud = [0.5, MAX_SAMPLE_AMPLITUDE * 1.000_001]
    with raises(SpectralEditorError):
        canonicalize_sample("s", too_loud[1])
    with raises(SpectralEditorError):
        canonicalize_sample("s", 10**400)
    with raises(SpectralEditorError):
        apply_spectral_masks(too_loud, SpectralConfig(), [])
    with raises(SpectralEditorError):
        find_silence_mono(too_loud, 48_000.0, -40.0, 1.0)
    with raises(SpectralEditorError):
        find_clipping_mono(too_loud, 0.9, 1)
    with raises(SpectralEditorError):
        phase_correlation(too_loud, [0.1, 0.2])
    with raises(SpectralEditorError):
        measure_loudness([too_loud], LoudnessConfig())

    # Subnormals and -0.0 canonicalized to +0.0
    for tiny in (-0.0, 1.0e-31, -1.0e-31, 5.0e-324, -5.0e-324):
        clean = canonicalize_sample("s", tiny)
        assert clean == 0.0 and math.copysign(1.0, clean) == 1.0
    assert canonicalize_sample("s", SUBNORMAL_THRESHOLD) == SUBNORMAL_THRESHOLD


def test_hostile_cwe369_zero_divisors_zero_dimensions_and_zero_energy_guards() -> None:
    for zero in (0.0, -0.0):
        with raises(SpectralEditorError) as exc:
            KWeightingFilter(zero, 1)
        assert exc.value.kind == "ZeroDivision"
        with raises(SpectralEditorError) as exc:
            SpectralRegion.new(0, 10, 100.0, 200.0, 0, 0, zero)
        assert exc.value.kind == "ZeroDivision"
        with raises(SpectralEditorError) as exc:
            find_onsets([0.1] * 128, 48_000.0, OnsetConfig(threshold_factor=zero))
        assert exc.value.kind == "ZeroDivision"
        with raises(SpectralEditorError) as exc:
            truncate_silence_mono(
                [0.1] * 128, TruncateSilenceConfig(compression_ratio=zero)
            )
        assert exc.value.kind == "ZeroDivision"

    with raises(SpectralEditorError) as exc:
        KWeightingFilter(48_000.0, 0)
    assert exc.value.kind == "ZeroDimension"
    reg = SpectralRegion.new(0, 10, 100.0, 500.0, 0, 0, 48_000.0)
    with raises(SpectralEditorError) as exc:
        SpectralSpotHeal.new(reg, 0, 1.0)
    assert exc.value.kind == "ZeroDimension"
    with raises(SpectralEditorError) as exc:
        find_clipping_mono([0.5] * 16, 0.5, 0)
    assert exc.value.kind == "ZeroDimension"
    with raises(SpectralEditorError) as exc:
        find_silence([], 48_000.0, -40.0, 10.0)
    assert exc.value.kind == "ZeroDimension"
    with raises(SpectralEditorError) as exc:
        find_silence([[]], 48_000.0, -40.0, 10.0)
    assert exc.value.kind == "ZeroDimension"

    # Zero-energy correlation guard
    assert phase_correlation([0.0] * 64, [0.0] * 64) == 0.0
    assert phase_correlation([1.0] * 64, [1.0] * 64) == 0.0
    assert phase_correlation([1.0e-20] * 64, [1.0e-20] * 64) == 0.0
    tiny_sig = [1.0e-20 * math.sin(i * 0.1) for i in range(64)]
    norm_sig = [math.sin(i * 0.1) for i in range(64)]
    assert phase_correlation(tiny_sig, norm_sig) == 0.0

    # COLA_NORM_FLOOR silent edge safety
    silent = [0.0] * 1_024
    mask = SpectralMask.new(
        SpectralRegion.new(0, 1_024, 100.0, 4_000.0, 4, 2, 48_000.0), 24.0
    )
    out = apply_spectral_masks(
        silent, SpectralConfig(fft_size=256, hop_size=64), [mask]
    )
    assert all(x == 0.0 for x in out)
    assert COLA_NORM_FLOOR > 0.0

    # Jury stability triangle & finalize_biquad guards
    with raises(SpectralEditorError) as exc:
        verify_biquad_poles(0.0, 1.0)
    assert exc.value.kind == "UnstableFilter"
    with raises(SpectralEditorError) as exc:
        verify_biquad_poles(float("nan"), 0.5)
    assert exc.value.kind == "UnstableFilter"
    with raises(SpectralEditorError) as exc:
        verify_biquad_poles(1.5, 0.4)
    assert exc.value.kind == "UnstableFilter"
    with raises(SpectralEditorError) as exc:
        finalize_biquad(1.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    assert exc.value.kind == "ZeroDivision"
    with raises(SpectralEditorError) as exc:
        finalize_biquad(float("inf"), 0.0, 0.0, 1.0, 0.0, 0.0)
    assert exc.value.kind == "UnstableFilter"
    st = BiquadState()
    with raises(SpectralEditorError) as exc:
        st.process_sample(
            KWeightingFilter(48_000.0, 1).stage1_coeffs(), float("nan")
        )
    assert exc.value.kind == "NonFiniteOutput"


def test_hostile_cwe400_and_cwe407_caps_and_upfront_work_budget_enforced() -> None:
    ch_over = [[0.0] * 16 for _ in range(MAX_CHANNELS + 1)]
    with raises(SpectralEditorError) as exc:
        measure_loudness(ch_over, LoudnessConfig())
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        find_silence(ch_over, 48_000.0, -40.0, 10.0)
    assert exc.value.kind == "LimitExceeded"

    # Huge lazy Sequence > MAX_INPUT_FRAMES fails in O(1) without materializing
    huge = _HugeSeq(MAX_INPUT_FRAMES + 1)
    with raises(SpectralEditorError) as exc:
        find_clipping_mono(huge, 0.9, 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        measure_true_peak_4x([huge])
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        apply_spectral_masks(huge, SpectralConfig(), [])
    assert exc.value.kind == "LimitExceeded"

    reg = SpectralRegion.new(0, 128, 100.0, 1000.0, 4, 2, 48_000.0)
    too_many_masks = [SpectralMask.new(reg, -6.0)] * (MAX_MASKS + 1)
    with raises(SpectralEditorError) as exc:
        apply_spectral_masks(
            [0.0] * 512,
            SpectralConfig(fft_size=128, hop_size=32),
            too_many_masks,
        )
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        SpectralRegion.new(0, 128, 100.0, 1000.0, MAX_FEATHER_BINS + 1, 0, 48_000.0)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        SpectralRegion.new(0, 128, 100.0, 1000.0, 0, MAX_FEATHER_FRAMES + 1, 48_000.0)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        SpectralSpotHeal.new(reg, MAX_SPOT_RADIUS + 1, 1.0)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        apply_spectral_masks(
            [0.0] * 512, SpectralConfig(fft_size=MAX_FFT_SIZE * 2), []
        )
    assert exc.value.kind == "LimitExceeded"

    # Parameter range checks
    with raises(SpectralEditorError):
        SpectralMask.new(reg, MIN_GAIN_DB - 0.1)
    with raises(SpectralEditorError):
        SpectralMask.new(reg, MAX_GAIN_DB + 0.1)
    with raises(SpectralEditorError):
        find_clipping_mono([0.5] * 16, MIN_CLIP_THRESHOLD - 0.01, 1)
    with raises(SpectralEditorError):
        find_clipping_mono([0.5] * 16, MAX_CLIP_THRESHOLD + 0.01, 1)
    with raises(SpectralEditorError):
        KWeightingFilter(MIN_SAMPLE_RATE_HZ - 1.0, 1)
    with raises(SpectralEditorError):
        KWeightingFilter(MAX_SAMPLE_RATE_HZ + 1.0, 1)
    with raises(SpectralEditorError):
        normalize_lufs([[0.2] * 64], LoudnessConfig(), MIN_LUFS - 1.0, -1.0)
    with raises(SpectralEditorError):
        normalize_lufs([[0.2] * 64], LoudnessConfig(), MAX_LUFS + 0.1, -1.0)
    with raises(SpectralEditorError):
        normalize_lufs([[0.2] * 64], LoudnessConfig(), -14.0, MIN_TRUE_PEAK_DBTP - 0.1)
    with raises(SpectralEditorError):
        normalize_lufs([[0.2] * 64], LoudnessConfig(), -14.0, MAX_TRUE_PEAK_DBTP + 0.1)

    # WorkBudget negative / bool / NaN / exhaustion zeroing
    wb = WorkBudget(10)
    assert wb.limit() == 10
    with raises(SpectralEditorError):
        wb.charge(-1)
    with raises(SpectralEditorError):
        wb.charge(True)
    with raises(SpectralEditorError):
        wb.charge(float("nan"))  # type: ignore[arg-type]
    assert wb.remaining() == 10
    with raises(SpectralEditorError) as exc:
        wb.charge(11)
    assert exc.value.kind == "LimitExceeded"
    assert wb.remaining() == 0

    buf = [0.25] * 512
    cfg_small = SpectralConfig(fft_size=128, hop_size=32)
    heal_one = [SpectralSpotHeal.new(reg, 2, 1.0)]
    for call in (
        lambda b: apply_spectral_masks_with_budget(buf, cfg_small, [], b),
        lambda b: apply_spot_heal_with_budget(buf, cfg_small, heal_one, b),
        lambda b: find_silence_with_budget([buf], 48_000.0, -40.0, 10.0, b),
        lambda b: measure_loudness_with_budget([buf], LoudnessConfig(), b),
        lambda b: find_onsets_with_budget(
            buf, 48_000.0, OnsetConfig(fft_size=128, hop_size=64), b
        ),
        lambda b: phase_correlation_with_budget(buf, buf, b),
        lambda b: truncate_silence_with_budget([buf], TruncateSilenceConfig(), b),
        lambda b: normalize_lufs_with_budget([buf], LoudnessConfig(), -14.0, -1.0, b),
        lambda b: apply_spectral_masks_block_with_budget([buf], cfg_small, [], b),
    ):
        tiny_b = WorkBudget(100)
        with raises(SpectralEditorError) as exc:
            call(tiny_b)
        assert exc.value.kind == "LimitExceeded"
        assert tiny_b.remaining() == 0

    # Inner-loop WorkBudget enforcement on 16ch upfront budget
    big_16ch = [[0.1] * 200 for _ in range(16)]
    assert len(find_sound(big_16ch, 48_000.0, -40.0, 1.0)) == 1
    b_under = WorkBudget(3_199)
    with raises(SpectralEditorError) as exc:
        find_silence_with_budget(big_16ch, 48_000.0, -40.0, 1.0, b_under)
    assert exc.value.kind == "LimitExceeded"
    assert b_under.remaining() == 0


def test_hostile_sequences_atomicity_configs_and_warrant_helpers() -> None:
    # Reject str/bytes/bytearray/memoryview upfront
    for bad_seq in (
        b"\x00\x01\x02",
        bytearray(b"\x00\x01"),
        "abcd",
        memoryview(b"ab"),
    ):
        with raises(SpectralEditorError) as exc:
            apply_spectral_masks(bad_seq, SpectralConfig(), [])  # type: ignore[arg-type]
        assert exc.value.kind == "ShapeMismatch"
        with raises(SpectralEditorError) as exc:
            find_silence_mono(bad_seq, 48_000.0, -40.0, 10.0)  # type: ignore[arg-type]
        assert exc.value.kind == "ShapeMismatch"
        with raises(SpectralEditorError) as exc:
            measure_loudness([bad_seq], LoudnessConfig())  # type: ignore[list-item]
        assert exc.value.kind == "ShapeMismatch"
        with raises(SpectralEditorError) as exc:
            apply_spectral_masks_block_inplace(
                [bad_seq], SpectralConfig(), []  # type: ignore[list-item]
            )
        assert exc.value.kind == "ShapeMismatch"

    # Shape mismatch rejected before processing
    with raises(SpectralEditorError) as exc:
        apply_spectral_masks_block(
            [[0.1] * 128, [0.1] * 64],
            SpectralConfig(fft_size=64, hop_size=16),
            [],
        )
    assert exc.value.kind == "ShapeMismatch"
    with raises(SpectralEditorError) as exc:
        phase_correlation([0.1] * 128, [0.1] * 64)
    assert exc.value.kind == "ShapeMismatch"

    # In-place normalize_lufs on silence (< -70 LKFS) leaves caller buffers unchanged
    orig_silent = [[1.0e-5] * 2_000, [1.0e-5] * 2_000]
    buf = [list(orig_silent[0]), list(orig_silent[1])]
    with raises(SpectralEditorError) as exc:
        normalize_lufs_inplace(buf, LoudnessConfig(), -14.0, -1.0)
    assert exc.value.kind == "InsufficientSignal"
    assert buf == orig_silent

    # Multi-channel partial write rollback when channel 1 rejects float writes
    ch0 = [
        0.2 * math.sin(2.0 * math.pi * 1_000.0 * i / 48_000.0)
        for i in range(1_024)
    ]
    ch0_orig = list(ch0)
    ch1_ro = _RejectFloatWrite(list(ch0))
    with raises(SpectralEditorError) as exc:
        normalize_lufs_inplace([ch0, ch1_ro], LoudnessConfig(), -14.0, -1.0)
    assert exc.value.kind == "ShapeMismatch"
    assert ch0 == ch0_orig

    # In-place immutable tuple rejected
    with raises(SpectralEditorError) as exc:
        apply_spectral_masks_block_inplace(
            [(0.1, 0.2)], SpectralConfig(), []  # type: ignore[list-item]
        )
    assert exc.value.kind == "ShapeMismatch"

    # In-place spectral edit atomic on invalid mask
    orig_tone = [[0.25] * 512]
    buf_tone = [list(orig_tone[0])]
    bad_mask = SpectralMask(
        SpectralRegion(300, 900, 100.0, 1_000.0, 2, 2), -12.0
    )
    with raises(SpectralEditorError):
        apply_spectral_masks_block_inplace(
            buf_tone, SpectralConfig(fft_size=128, hop_size=32), [bad_mask]
        )
    assert buf_tone == orig_tone

    # KWeightingFilter process_sample bounds & atomicity
    kf = KWeightingFilter(48_000.0, 1)
    ref = KWeightingFilter(48_000.0, 1)
    assert abs(kf.process_sample(0, 0.25) - ref.process_sample(0, 0.25)) < 1.0e-15
    with raises(SpectralEditorError) as exc:
        kf.process_sample(1, 0.5)
    assert exc.value.kind == "ShapeMismatch"
    with raises(SpectralEditorError):
        kf.process_sample(0, 1.0e200)
    with raises(SpectralEditorError):
        kf.process_sample(0, float("nan"))
    assert kf.process_sample(0, -0.35) == ref.process_sample(0, -0.35)

    # Config / FFT / HPSS / Freeze / Morph / ChannelWeights edge rejections
    with raises(SpectralEditorError):
        SpectralConfig(fft_size=100, hop_size=25).validate()
    with raises(SpectralEditorError):
        SpectralConfig(fft_size=128, hop_size=2).validate()
    with raises(SpectralEditorError):
        SpectralConfig(fft_size=0).validate()
    with raises(SpectralEditorError):
        SpectralConfig(fft_size=32).validate()
    with raises(SpectralEditorError):
        SpectralConfig(fft_size=128, hop_size=0).validate()
    with raises(SpectralEditorError):
        find_onsets([0.1] * 256, 384_000.0, OnsetConfig(fft_size=8_192, hop_size=1))
    with raises(SpectralEditorError):
        rfft_scalar([0.0] * 3)
    with raises(SpectralEditorError):
        irfft_scalar([0.0] * 4, 4)
    cfg64 = SpectralConfig(fft_size=64, hop_size=16)
    with raises(SpectralEditorError):
        spectral_freeze([0.1] * 128, cfg64, freeze_frame=200)
    with raises(SpectralEditorError):
        spectral_freeze([0.1] * 128, cfg64, output_frames=0)
    with raises(SpectralEditorError):
        spectral_freeze([0.1] * 128, cfg64, output_frames=MAX_OUTPUT_FRAMES + 1)
    with raises(SpectralEditorError):
        spectral_morph([0.1] * 128, [0.1] * 64, cfg64)
    with raises(SpectralEditorError):
        hpss([0.1] * 128, cfg64, kernel_time=4)
    with raises(SpectralEditorError):
        hpss([0.1] * 128, cfg64, kernel_freq=MAX_HPSS_KERNEL + 2)
    with raises(SpectralEditorError):
        resolve_channel_weights(2, ChannelWeights.custom([1.0]))
    with raises(SpectralEditorError):
        resolve_channel_weights(2, "bad")  # type: ignore[arg-type]

    # Warrant helper rejections
    with raises(SpectralEditorError) as exc:
        validate_sample_rate_int(0)
    assert exc.value.kind == "ZeroDivision"
    with raises(SpectralEditorError):
        validate_sample_rate_int(7_999)
    with raises(SpectralEditorError) as exc:
        validate_input_frames(MAX_INPUT_FRAMES + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        validate_output_frames(MAX_OUTPUT_FRAMES + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        validate_mask_count(MAX_MASKS + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        validate_feather_bins(MAX_FEATHER_BINS + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        validate_feather_frames(MAX_FEATHER_FRAMES + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(SpectralEditorError) as exc:
        validate_spot_radius(0)
    assert exc.value.kind == "ZeroDimension"
    with raises(SpectralEditorError):
        validate_mask_gain_cdb(2_401)
    with raises(SpectralEditorError):
        validate_clip_threshold_milli(99)
    with raises(SpectralEditorError) as exc:
        validate_min_run(0)
    assert exc.value.kind == "ZeroDimension"
    with raises(SpectralEditorError):
        validate_spectral_region_frames(500, 500, 1_000)
    with raises(SpectralEditorError) as exc:
        charge_work_budget(10, 11)
    assert exc.value.kind == "LimitExceeded"

    # Extra error.py / spectral_edit.py / finders.py / _fft.py boundary checks
    err_ovf = SpectralEditorError.arithmetic_overflow("mul")
    assert err_ovf.kind == "ArithmeticOverflow"
    with raises(SpectralEditorError):
        validate_channels(-1)
    with raises(SpectralEditorError):
        validate_budget_arg("bad")
    with raises(SpectralEditorError):
        apply_spectral_masks([], SpectralConfig(), [])
    with raises(SpectralEditorError):
        apply_spectral_masks_block("bad", SpectralConfig(), [])  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        validate_mutable_audio_block_with_budget(
            "bad", 1, 2, WorkBudget()  # type: ignore[arg-type]
        )
    with raises(SpectralEditorError):
        validate_mutable_audio_block_with_budget([], 1, 2, WorkBudget())
    with raises(SpectralEditorError):
        validate_mutable_audio_block_with_budget([[0.1]], 2, 2, WorkBudget())
    with raises(SpectralEditorError):
        validate_mutable_audio_block_with_budget(
            [[0.1] for _ in range(MAX_CHANNELS + 1)], 1, MAX_CHANNELS, WorkBudget()
        )
    with raises(SpectralEditorError):
        validate_mutable_audio_block_with_budget([[]], 1, 2, WorkBudget())
    with raises(SpectralEditorError):
        validate_mutable_audio_block_with_budget(
            [[0.1], [0.1, 0.2]], 1, 2, WorkBudget()
        )
    with raises(SpectralEditorError):
        validate_mutable_audio_block_with_budget(
            [_HugeSeq(MAX_INPUT_FRAMES + 1)], 1, 2, WorkBudget()  # type: ignore[list-item]
        )

    # write_back_inplace atomic success and rollback
    dst_ok = [0.0, 0.0]
    write_back_inplace(dst_ok, [0.25, -0.25])
    assert dst_ok == [0.25, -0.25]
    with raises(SpectralEditorError):
        write_back_inplace(_RejectFloatWrite([0.5, 0.5]), [0.1, 0.2])

    assert finish_output_sample(1.0e10) == MAX_SAMPLE_AMPLITUDE
    with raises(SpectralEditorError):
        finish_output_sample(float("inf"))

    # Negative warrant integer domains
    for fn in (
        validate_input_frames,
        validate_output_frames,
        validate_mask_count,
        validate_feather_bins,
        validate_feather_frames,
        validate_spot_radius,
        validate_min_run,
    ):
        with raises(SpectralEditorError):
            fn(-1)
    with raises(SpectralEditorError):
        validate_spectral_region_frames(0, 1, -1)
    with raises(SpectralEditorError):
        charge_work_budget(-1, 0)
    with raises(SpectralEditorError):
        flush_subnormal_abs(-1, 0)

    # Config / Mask / Heal / Onset / Truncate / FFT invalid inputs
    with raises(SpectralEditorError):
        SpectralConfig(fft_size=-1).validate()
    with raises(SpectralEditorError):
        SpectralConfig(fft_size=128, hop_size=-1).validate()
    with raises(SpectralEditorError):
        SpectralConfig(window="bad").validate()  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        SpectralRegion.new(0, 10, 100.0, 200.0, -1, 0, 48_000.0)
    with raises(SpectralEditorError):
        SpectralRegion.new(0, 10, 100.0, 200.0, 0, -1, 48_000.0)
    with raises(SpectralEditorError):
        SpectralMask.new("bad", 0.0)  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        SpectralSpotHeal.new("bad", 1, 1.0)  # type: ignore[arg-type]
    reg_local = SpectralRegion.new(0, 10, 100.0, 200.0, 0, 0, 48_000.0)
    with raises(SpectralEditorError):
        SpectralSpotHeal.new(reg_local, -1, 1.0)
    with raises(SpectralEditorError):
        apply_spectral_masks([0.1] * 128, cfg64, ["bad"])  # type: ignore[list-item]
    with raises(SpectralEditorError):
        apply_spot_heal_with_budget(
            [0.1] * 128, cfg64, ["bad"], WorkBudget()  # type: ignore[list-item]
        )
    with raises(SpectralEditorError):
        apply_spectral_masks([0.1] * 128, "bad", [])  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        find_clipping_mono([0.5] * 16, 0.5, -1)
    with raises(SpectralEditorError):
        find_onsets([0.1] * 128, 48_000.0, "bad")  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        find_onsets([0.1] * 128, 48_000.0, OnsetConfig(fft_size=-1))
    with raises(SpectralEditorError):
        find_onsets([0.1] * 128, 48_000.0, OnsetConfig(fft_size=0))
    with raises(SpectralEditorError):
        find_onsets([0.1] * 128, 48_000.0, OnsetConfig(fft_size=32))
    with raises(SpectralEditorError):
        find_onsets([0.1] * 128, 48_000.0, OnsetConfig(fft_size=MAX_FFT_SIZE * 2))
    with raises(SpectralEditorError):
        find_onsets([0.1] * 128, 48_000.0, OnsetConfig(fft_size=100))
    with raises(SpectralEditorError):
        find_onsets([0.1] * 128, 48_000.0, OnsetConfig(fft_size=128, hop_size=-1))
    with raises(SpectralEditorError):
        find_onsets([0.1] * 128, 48_000.0, OnsetConfig(fft_size=128, hop_size=0))
    with raises(SpectralEditorError):
        truncate_silence([[0.1] * 128], "bad")  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        measure_loudness([[0.1] * 128], "bad")  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        hpss([0.1] * 128, cfg64, kernel_time=0)
    with raises(SpectralEditorError):
        rfft_scalar([float("nan"), 0.0])
    with raises(SpectralEditorError):
        irfft_scalar([float("nan"), 0.0, 0.0, 0.0], 2)
    with raises(SpectralEditorError):
        irfft_scalar([0.0] * 4, 3)


def test_hostile_round1_domain_and_scalar_hardening() -> None:
    """Regression coverage for Round-1 Findings 1, 2, and 3."""
    with raises(SpectralEditorError):
        SpectralRegion(True, 1, 0, 2, 0, 0)  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        SpectralMask("evil", -6.0)  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        SpectralSpotHeal("evil", 1, 1.0)  # type: ignore[arg-type]

    with raises(SpectralEditorError):
        ChannelWeights("custom", 123)  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        ChannelWeights("auto", (1.0,))

    with raises(SpectralEditorError):
        AudioRegion(True, 1, 0.5, -6.0)  # type: ignore[arg-type]
    reg = AudioRegion(0, 10, 0.5, -6.0)
    with raises(SpectralEditorError):
        reg.duration_ms(True)  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        ClipRegion(0, True, 1, 1, 0.5)  # type: ignore[arg-type]
    with raises(SpectralEditorError):
        LoudnessReport(
            True, -20.0, -20.0, [], [], 1.0, 0.5, -6.0  # type: ignore[arg-type]
        )

    for bad_type in (True, False, "x"):
        with raises(SpectralEditorError):
            flush_denormal_unchecked(bad_type)  # type: ignore[arg-type]
    for nf in (math.nan, math.inf, -math.inf):
        assert flush_denormal_unchecked(nf) == 0.0
    for bad in (True, False, "x", math.nan, math.inf, -math.inf):
        with raises(SpectralEditorError):
            verify_biquad_poles(bad, 0.0)  # type: ignore[arg-type]
        with raises(SpectralEditorError):
            BiquadCoeffs(bad, 0.0, 0.0, 0.0, 0.0, 0.0)  # type: ignore[arg-type]
        with raises(SpectralEditorError):
            finalize_biquad(bad, 0.0, 0.0, 1.0, 0.0, 0.0)  # type: ignore[arg-type]


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests."""
    register_module_tests(suite, "hostile_inputs", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
