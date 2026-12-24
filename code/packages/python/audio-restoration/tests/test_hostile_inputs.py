"""Hostile-input tests for audio-restoration (AUD03)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_restoration import (
    MAX_CHAIN_STAGES,
    MAX_CHANNELS,
    MAX_CLICK_RUN,
    MAX_CLICK_WINDOW,
    MAX_CLIP_RUN,
    MAX_FFT_SIZE,
    MAX_FREQ_SMOOTHING_BINS,
    MAX_HUM_HARMONICS,
    MAX_INPUT_FRAMES,
    MAX_SAMPLE_AMPLITUDE,
    SUBNORMAL_THRESHOLD,
    DcRemover,
    DcRemoverConfig,
    DeClicker,
    DeClickerConfig,
    DeClipper,
    DeClipperConfig,
    DeCrackle,
    DeCrackleConfig,
    DeEsser,
    DeEsserConfig,
    DeHummer,
    DeHummerConfig,
    PhaseRepair,
    PhaseRepairConfig,
    RestorationChain,
    RestorationError,
    SpectralDenoiser,
    SpectralDenoiserConfig,
    WorkBudget,
    canonicalize_sample,
    canonicalize_scalar,
    charge_work_budget,
    finalize_biquad,
    flush_denormal_unchecked,
    remove_dc_mean,
    validate_channels,
    validate_click_run,
    validate_clip_run,
    validate_clip_threshold_milli,
    validate_dc_pole_bps,
    validate_deess_freq_hz,
    validate_deess_ratio_centi,
    validate_fft_size,
    validate_freq_smoothing,
    validate_hum_harmonics,
    validate_input_frames,
    validate_reduction_cdb,
    validate_sample_rate,
    validate_sample_rate_int,
    verify_biquad_poles,
)


def test_hostile_cwe20_nan_inf_bool_and_unstable_filters() -> None:
    for bad in (float("nan"), float("inf"), float("-inf"), True, False, "bad"):
        with raises(RestorationError):
            canonicalize_sample("x", bad)
        with raises(RestorationError):
            canonicalize_scalar("x", bad)
        with raises(RestorationError):
            validate_sample_rate(bad)

    for b in (True, False):
        with raises(RestorationError):
            validate_channels(b)
        with raises(RestorationError):
            validate_fft_size(b)
        with raises(RestorationError):
            WorkBudget(b)  # type: ignore[arg-type]

    with raises(RestorationError) as exc:
        validate_sample_rate(0.0)
    assert exc.value.kind == "ZeroDivision"
    with raises(RestorationError) as exc:
        validate_channels(0)
    assert exc.value.kind == "ZeroDimension"
    with raises(RestorationError):
        canonicalize_sample("s", MAX_SAMPLE_AMPLITUDE + 1.0)
    assert math.copysign(1.0, flush_denormal_unchecked(-0.0)) == 1.0
    assert flush_denormal_unchecked(1.0e-32) == 0.0
    assert SUBNORMAL_THRESHOLD == 1.0e-30

    # Jury stability triangle / unstable biquads fail closed
    with raises(RestorationError) as exc:
        verify_biquad_poles(0.0, 1.0)
    assert exc.value.kind == "UnstableFilter"
    with raises(RestorationError) as exc:
        verify_biquad_poles(float("nan"), 0.5)
    assert exc.value.kind == "UnstableFilter"
    with raises(RestorationError) as exc:
        finalize_biquad(1.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    assert exc.value.kind == "ZeroDivision"

    # Nyquist guard on DeEsser
    with raises(RestorationError):
        DeEsser(8_000.0, 1, DeEsserConfig(sibilance_freq_hz=6_000.0))


def test_hostile_cwe400_limits_budget_and_atomic_rollback() -> None:
    with raises(RestorationError) as exc:
        validate_channels(MAX_CHANNELS + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(RestorationError) as exc:
        validate_input_frames(MAX_INPUT_FRAMES + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(RestorationError) as exc:
        validate_fft_size(MAX_FFT_SIZE * 2)
    assert exc.value.kind == "LimitExceeded"
    with raises(RestorationError) as exc:
        validate_freq_smoothing(MAX_FREQ_SMOOTHING_BINS + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(RestorationError) as exc:
        validate_click_run(MAX_CLICK_RUN + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(RestorationError) as exc:
        validate_clip_run(MAX_CLIP_RUN + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(RestorationError) as exc:
        validate_hum_harmonics(MAX_HUM_HARMONICS + 1)
    assert exc.value.kind == "LimitExceeded"
    with raises(RestorationError) as exc:
        DeClicker(DeClickerConfig(window_size=MAX_CLICK_WINDOW + 2))
    assert exc.value.kind == "LimitExceeded"
    with raises(RestorationError):
        DeClicker(DeClickerConfig(window_size=14))  # even rejected

    # SpectralDenoiser missing noise profile
    den = SpectralDenoiser(SpectralDenoiserConfig(fft_size=128, hop_size=32))
    with raises(RestorationError) as exc:
        den.process([0.1] * 256)
    assert exc.value.kind == "MissingNoiseProfile"

    # RestorationChain stage cap and atomic rollback on budget exhaustion
    chain = RestorationChain(48_000.0, 2)
    for _ in range(MAX_CHAIN_STAGES):
        chain.add_dc_remover(DcRemoverConfig())
    with raises(RestorationError) as exc:
        chain.add_dc_remover(DcRemoverConfig())
    assert exc.value.kind == "LimitExceeded"
    assert chain.stage_count() == MAX_CHAIN_STAGES

    ch_bufs = [[0.25] * 256, [-0.25] * 256]
    orig = [list(ch_bufs[0]), list(ch_bufs[1])]
    with raises(RestorationError) as exc:
        chain.process_block_with_budget(ch_bufs, 50)
    assert exc.value.kind == "LimitExceeded"
    assert ch_bufs == orig

    # Atomic rollback on bad sample in inplace processing
    dc = DcRemover(1, DcRemoverConfig())
    buf = [0.2, 0.4, float("nan"), 0.5]
    with raises(RestorationError):
        dc.process_inplace(0, buf)
    assert buf[0] == 0.2 and buf[1] == 0.4 and math.isnan(buf[2])

    # Denoiser sample rate mismatch in RestorationChain
    den.capture_noise_profile([0.01] * 256)
    chain2 = RestorationChain(44_100.0, 1)
    with raises(RestorationError) as exc:
        chain2.add_spectral_denoiser(den)
    assert exc.value.kind == "ShapeMismatch"


def test_hostile_config_and_warrant_errors() -> None:
    with raises(RestorationError):
        DcRemover(1, "bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        DcRemover(1, DcRemoverConfig(pole_r=0.9))
    with raises(RestorationError):
        DeHummer(48_000.0, 1, "bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        DeHummer(48_000.0, 1, DeHummerConfig(harmonics=0))
    with raises(RestorationError):
        DeEsser(48_000.0, 1, "bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        DeClicker("bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        DeClicker(DeClickerConfig(interpolation_mode="bad"))
    with raises(RestorationError):
        DeCrackle(DeCrackleConfig(max_crackle_len=99))
    with raises(RestorationError):
        DeClipper("bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        DeClipper(DeClipperConfig(method="bad"))
    with raises(RestorationError):
        SpectralDenoiser("bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        SpectralDenoiser(SpectralDenoiserConfig(fft_size=100, hop_size=25))
    with raises(RestorationError):
        SpectralDenoiser(SpectralDenoiserConfig(fft_size=128, hop_size=2))
    with raises(RestorationError):
        PhaseRepair(PhaseRepairConfig(max_delay_frames=9_999))

    pr = PhaseRepair()
    with raises(RestorationError):
        pr.process([0.1, 0.2], [0.1])
    assert pr.process([], []) == ([], [])
    assert remove_dc_mean([]) == ([], 0.0)

    # Warrant integer helpers
    with raises(RestorationError):
        validate_sample_rate_int(0)
    with raises(RestorationError):
        validate_reduction_cdb(5000)
    with raises(RestorationError):
        validate_clip_threshold_milli(50)
    with raises(RestorationError):
        validate_deess_freq_hz(6_000, 8_000)
    with raises(RestorationError):
        validate_deess_ratio_centi(0)
    with raises(RestorationError):
        validate_dc_pole_bps(9_000)
    with raises(RestorationError):
        charge_work_budget(5, 6)

    # Non-sequence, OOB channel index, and extra edge cases
    dc = DcRemover(1, DcRemoverConfig())
    with raises(RestorationError):
        dc.process(0, "bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        dc.process(5, [0.1])
    assert dc.process(0, []) == []
    hum = DeHummer(48_000.0, 1, DeHummerConfig())
    with raises(RestorationError):
        hum.process(0, "bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        hum.process(5, [0.1])
    assert hum.process(0, []) == []
    deess = DeEsser(48_000.0, 1, DeEsserConfig())
    with raises(RestorationError):
        deess.process(0, "bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        deess.process(5, [0.1])
    assert deess.process(0, []) == []
    with raises(RestorationError):
        DeClicker().process("bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        DeClipper().process("bad")  # type: ignore[arg-type]
    den = SpectralDenoiser(SpectralDenoiserConfig(fft_size=128, hop_size=32))
    with raises(RestorationError):
        den.capture_noise_profile([])
    with raises(RestorationError):
        den.capture_noise_profile("bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        den.process("bad")  # type: ignore[arg-type]
    chain = RestorationChain(48_000.0, 1)
    with raises(RestorationError):
        chain.add_spectral_denoiser("bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        chain.add_spectral_denoiser(den)
    with raises(RestorationError):
        chain.process("bad")  # type: ignore[arg-type]
    with raises(RestorationError):
        chain.process(["bad"])  # type: ignore[list-item]
    with raises(RestorationError):
        chain.process([[0.1], [0.2]])
    with raises(RestorationError):
        chain.process_block_with_budget([[0.1]], -1)
    with raises(RestorationError):
        canonicalize_sample("x", 10**400)
    with raises(RestorationError):
        validate_input_frames(-1)
    with raises(RestorationError):
        validate_fft_size(0)
    with raises(RestorationError):
        validate_click_run(0)
    with raises(RestorationError):
        validate_clip_run(0)
    with raises(RestorationError):
        validate_hum_harmonics(0)
    with raises(RestorationError):
        validate_freq_smoothing(-1)
    with raises(RestorationError):
        validate_deess_freq_hz(6_000, 0)
    with raises(RestorationError):
        validate_sample_rate_int(100)

    # Finding 7: WorkBudget negative / bool / NaN / exhaustion zeroing
    wb = WorkBudget(10)
    with raises(RestorationError):
        wb.charge(-1_000_000)
    with raises(RestorationError):
        wb.charge(True)
    with raises(RestorationError):
        wb.charge(float("nan"))  # type: ignore[arg-type]
    assert wb.remaining() == 10
    with raises(RestorationError) as exc:
        wb.charge(11)
    assert exc.value.kind == "LimitExceeded"
    assert wb.remaining() == 0

    # Finding 8 & 9: bytes/bytearray/tuple/huge Sequence rejected upfront + atomic
    den.capture_noise_profile([0.01] * 256)
    for bad_seq in (
        b"\x00\x01\x02\x03",
        bytearray(b"\x00\x01"),
        "abcd",
        memoryview(b"ab"),
    ):
        with raises(RestorationError) as exc:
            dc.process(0, bad_seq)  # type: ignore[arg-type]
        assert exc.value.kind == "ShapeMismatch"
        with raises(RestorationError):
            hum.process(0, bad_seq)  # type: ignore[arg-type]
        with raises(RestorationError):
            deess.process(0, bad_seq)  # type: ignore[arg-type]
        with raises(RestorationError):
            DeClicker().process(bad_seq)  # type: ignore[arg-type]
        with raises(RestorationError):
            DeClipper().process(bad_seq)  # type: ignore[arg-type]
        with raises(RestorationError):
            den.process(bad_seq)  # type: ignore[arg-type]
        with raises(RestorationError):
            den.capture_noise_profile(bad_seq)  # type: ignore[arg-type]
        with raises(RestorationError):
            remove_dc_mean(bad_seq)  # type: ignore[arg-type]

    # Immutable tuple / bytearray in-place must fail closed AND not mutate state
    dc_ro = DcRemover(1, DcRemoverConfig())
    with raises(RestorationError) as exc:
        dc_ro.process_inplace(0, (0.5, 0.5))  # type: ignore[arg-type]
    assert exc.value.kind == "ShapeMismatch"
    assert dc_ro.process(0, [0.0]) == [0.0]

    ch_ro = RestorationChain(48_000.0, 1)
    ch_ro.add_dc_remover(DcRemoverConfig())
    with raises(RestorationError) as exc:
        ch_ro.process_block([bytearray(b"\x01\x02")])  # type: ignore[list-item]
    assert exc.value.kind == "ShapeMismatch"
    assert ch_ro.process([[0.0]]) == [[0.0]]

    # Huge lazy Sequence > MAX_INPUT_FRAMES fails in O(1) without materializing
    from collections.abc import MutableSequence, Sequence

    class _HugeSeq(Sequence[float]):
        def __len__(self) -> int:
            return MAX_INPUT_FRAMES + 5_000_000

        def __getitem__(self, idx: int | slice) -> float:  # type: ignore[override]
            raise AssertionError("should never iterate huge sequence")

    with raises(RestorationError) as exc:
        dc_ro.process(0, _HugeSeq())
    assert exc.value.kind == "LimitExceeded"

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

    with raises(RestorationError) as exc:
        dc_ro.process_inplace(0, _RejectFloatWrite([0.5, 0.5]))
    assert exc.value.kind == "ShapeMismatch"
    assert dc_ro.process(0, [0.0]) == [0.0]


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests."""
    register_module_tests(suite, "hostile_inputs", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
