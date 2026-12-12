"""Unit and parity tests for ``daw_eq_dynamics`` (``DAW05``)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_eq_dynamics import (
    MAX_EQ_BANDS,
    SURROUND_WEIGHT,
    Compressor,
    CompressorConfig,
    DetectionMode,
    EqBand,
    EqBandType,
    EqDynamicsError,
    EqTopology,
    GateState,
    LookaheadLimiter,
    LookaheadLimiterConfig,
    LoudnessMeter,
    NoiseGate,
    NoiseGateConfig,
    ParametricEq,
    db_to_linear,
    linear_to_db_floored,
    measure_true_peak,
    ms_to_samples,
    verify_biquad_poles,
)


def _sine_wave(freq_hz: float, sr: float, length: int, amp: float) -> list[float]:
    return [
        amp * math.sin(2.0 * math.pi * freq_hz * float(n) / sr)
        for n in range(length)
    ]


def test_eq_all_band_types_and_topologies_stable_and_accurate() -> None:
    types = [
        EqBandType.HPF,
        EqBandType.LPF,
        EqBandType.BANDPASS,
        EqBandType.NOTCH,
        EqBandType.PEAKING,
        EqBandType.LOW_SHELF,
        EqBandType.HIGH_SHELF,
    ]
    for topo in (EqTopology.ZDF_SVF, EqTopology.BIQUAD_DF2T):
        bands = [
            EqBand(
                enabled=True,
                band_type=bt,
                topology=topo,
                freq_hz=120.0 * float(i + 1),
                q=0.707,
                gain_db=(
                    6.0
                    if bt
                    in (EqBandType.PEAKING, EqBandType.LOW_SHELF, EqBandType.HIGH_SHELF)
                    else 0.0
                ),
            )
            for i, bt in enumerate(types)
        ]
        eq = ParametricEq(48_000.0, 2, bands)
        assert eq.sample_rate_hz() == 48_000.0
        assert eq.channels() == 2
        assert eq.band_count() == len(bands)
        for i in range(len(bands)):
            r = eq.band_max_pole_radius(i)
            assert r is not None and r < 1.0
            assert eq.band(i) is not None
        assert eq.band(len(bands)) is None
        assert eq.band_max_pole_radius(len(bands)) is None
        assert eq.band(-1) is None

        left = _sine_wave(1_000.0, 48_000.0, 512, 0.5)
        right = _sine_wave(1_000.0, 48_000.0, 512, 0.5)
        eq.process_block([left, right])
        assert all(math.isfinite(s) for s in left)
        assert all(math.isfinite(s) for s in right)


def test_eq_notch_attenuates_and_peaking_boosts_and_mutators() -> None:
    notch = ParametricEq(
        48_000.0,
        1,
        [
            EqBand(
                enabled=True,
                band_type=EqBandType.NOTCH,
                topology=EqTopology.ZDF_SVF,
                freq_hz=1_000.0,
                q=5.0,
                gain_db=0.0,
            )
        ],
    )
    sig = _sine_wave(1_000.0, 48_000.0, 4_096, 1.0)
    notch.process_block([sig])
    steady_peak = max(abs(x) for x in sig[3_072:])
    assert steady_peak < 0.05

    peak_eq = ParametricEq(
        48_000.0,
        1,
        [
            EqBand(
                enabled=True,
                band_type=EqBandType.PEAKING,
                topology=EqTopology.BIQUAD_DF2T,
                freq_hz=1_000.0,
                q=2.0,
                gain_db=6.0,
            )
        ],
    )
    sig2 = _sine_wave(1_000.0, 48_000.0, 4_096, 0.25)
    peak_eq.process_block([sig2])
    boosted_peak = max(abs(x) for x in sig2[3_072:])
    assert abs(boosted_peak - 0.499) < 0.03

    # Test bypass, set_band, set_bands, process_sample, reset, and equality
    eq2 = peak_eq.clone()
    assert eq2 == peak_eq
    eq2.reset()
    assert eq2 != peak_eq
    eq2.set_band(0, EqBand(enabled=False, freq_hz=1_000.0, q=1.0, gain_db=6.0))
    assert eq2.process_sample(0, 0.42) == 0.42
    eq2.set_bands([EqBand() for _ in range(MAX_EQ_BANDS)])
    assert eq2.band_count() == MAX_EQ_BANDS


def test_compressor_soft_knee_sidechain_lookahead_and_unlinked() -> None:
    comp = Compressor(
        48_000.0,
        2,
        CompressorConfig(
            mode=DetectionMode.PEAK,
            threshold_db=-20.0,
            ratio=4.0,
            knee_db=6.0,
            attack_ms=0.5,
            release_ms=50.0,
            makeup_db=0.0,
            lookahead_ms=2.0,
            rms_window_ms=10.0,
            link_channels=True,
        ),
    )
    assert comp.sample_rate_hz() == 48_000.0
    assert comp.channels() == 2
    assert comp.lookahead_frames() == 96
    assert comp.config().ratio == 4.0

    left = [0.1] * 512
    right = [0.1] * 512
    sc_hot = [0.9] * 512
    tel = comp.process_block([left, right], sidechain=[sc_hot])
    assert tel.max_gain_reduction_db < -10.0
    assert abs(left[500]) < 0.03
    assert abs(left[500] - right[500]) < 1e-12

    # Unlinked RMS + set_config changing lookahead + hard knee
    comp.set_config(
        CompressorConfig(
            mode=DetectionMode.RMS,
            threshold_db=-20.0,
            ratio=4.0,
            knee_db=0.0,
            attack_ms=0.0,
            release_ms=20.0,
            makeup_db=3.0,
            lookahead_ms=0.0,
            rms_window_ms=5.0,
            link_channels=False,
        )
    )
    assert comp.lookahead_frames() == 0
    comp.reset()
    u_left = [0.8] * 128
    u_right = [0.01] * 128
    u_tel = comp.process_block([u_left, u_right], sidechain=[sc_hot[:128]])
    assert u_tel.max_gain_reduction_db < 0.0
    comp.set_config(CompressorConfig(lookahead_ms=1.0))
    assert comp.lookahead_frames() == 48
    u2_l = [0.5] * 512
    u2_r = [0.05] * 512
    comp2 = Compressor(
        48_000.0,
        2,
        CompressorConfig(
            mode=DetectionMode.RMS,
            link_channels=False,
            threshold_db=-12.0,
            ratio=4.0,
            knee_db=0.0,
            attack_ms=1.0,
            rms_window_ms=1.0,
        ),
    )
    comp2.process_block([u2_l, u2_r])
    assert abs(u2_l[-1]) < 0.5
    assert abs(u2_r[-1] - 0.05) < 1e-12


def test_limiter_enforces_true_peak_ceiling_on_intersample_overshoot() -> None:
    lim = LookaheadLimiter(
        48_000.0,
        2,
        LookaheadLimiterConfig(
            ceiling_db=-1.0,
            lookahead_ms=5.0,
            release_ms=50.0,
            link_channels=True,
        ),
    )
    assert lim.sample_rate_hz() == 48_000.0
    assert lim.channels() == 2
    assert lim.lookahead_frames() == 240
    assert lim.config().ceiling_db == -1.0
    ceiling = lim.ceiling_linear()

    left = [0.0] * 1_024
    right = [0.0] * 1_024
    for i in range(512):
        v = 1.5 if (i // 2) % 2 == 0 else -1.5
        left[i] = v
        right[i] = -v * 0.8

    tel = lim.process_block([left, right])
    assert tel.min_gain_applied < 1.0
    assert tel.limited_samples > 0
    assert tel.output_peak <= ceiling + 1e-12
    post_tp = measure_true_peak([left, right])
    assert post_tp <= ceiling + 1.0e-9

    # Unlinked and 0 ms lookahead path
    lim.reset()
    lim_unlinked = LookaheadLimiter(
        48_000.0,
        2,
        LookaheadLimiterConfig(
            ceiling_db=-3.0,
            lookahead_ms=0.0,
            release_ms=10.0,
            link_channels=False,
        ),
    )
    ul = [1.5, -1.5, 1.5, 0.0, 0.0, 0.0]
    ur = [0.1, 0.1, 0.1, 0.1, 0.1, 0.1]
    lim_unlinked.process_block([ul, ur])
    assert measure_true_peak([ul, ur]) <= lim_unlinked.ceiling_linear() + 1.0e-9


def test_noise_gate_hysteresis_hold_floor_and_unlinked() -> None:
    gate = NoiseGate(
        1_000.0,
        1,
        NoiseGateConfig(
            threshold_db=-20.0,
            ratio=50.0,
            hysteresis_db=6.0,
            attack_ms=0.0,
            hold_ms=10.0,
            release_ms=0.0,
            floor_db=-60.0,
            link_channels=True,
        ),
    )
    assert gate.sample_rate_hz() == 1_000.0
    assert gate.channels() == 1
    assert gate.close_threshold_db() == -26.0
    assert gate.state() is GateState.CLOSED
    assert gate.config().floor_db == -60.0

    burst = [0.5] * 20
    tel1 = gate.process_block([burst])
    assert tel1.state is GateState.OPEN
    assert abs(burst[19] - 0.5) < 1e-9

    mid = [0.0708] * 25
    tel2 = gate.process_block([mid])
    assert tel2.state is GateState.OPEN
    assert abs(mid[24] - 0.0708) < 1e-9

    # Hold transitions on short quiet burst (<= 10 samples)
    short_quiet = [0.001] * 5
    tel_hold = gate.process_block([short_quiet])
    assert tel_hold.state is GateState.HOLD

    # Re-open from Hold
    reopen = [0.1] * 3
    tel_reopen = gate.process_block([reopen])
    assert tel_reopen.state is GateState.OPEN

    quiet = [0.001] * 20
    tel3 = gate.process_block([quiet])
    assert tel3.state is GateState.CLOSED
    assert abs(quiet[19]) <= 0.001 * 0.002

    # Unlinked + sidechain + set_config + reset
    gate2 = NoiseGate(
        1_000.0,
        2,
        NoiseGateConfig(
            threshold_db=-20.0,
            ratio=10.0,
            hysteresis_db=4.0,
            attack_ms=1.0,
            hold_ms=5.0,
            release_ms=5.0,
            floor_db=-40.0,
            link_channels=False,
        ),
    )
    sc = [0.5] * 10 + [0.0] * 15
    gl = [0.2] * 25
    gr = [0.2] * 25
    gate2.process_block_with_sidechain([gl, gr], sidechain=[sc])
    gate2.set_config(NoiseGateConfig(floor_db=-20.0))
    gate2.reset()
    assert gate2.state() is GateState.CLOSED


def test_loudness_meter_itu_bs1770_calibration_and_gating() -> None:
    for sr in (48_000.0, 44_100.0, 96_000.0):
        meter = LoudnessMeter(sr, 2)
        assert meter.sample_rate_hz() == sr
        assert meter.channels() == 2
        assert meter.channel_weights() == (1.0, 1.0)
        assert meter.hop_frames() == int(math.floor(0.1 * sr + 0.5))

        frames = int(sr * 3.5)
        s = _sine_wave(997.0, sr, frames, 0.1)
        pos = 0
        snap = meter.snapshot()
        while pos < frames:
            end = min(pos + 4_096, frames)
            snap = meter.process_block([s[pos:end], s[pos:end]])
            pos = end

        assert abs(snap.momentary_lufs - (-20.0)) < 0.25
        assert abs(snap.short_term_lufs - (-20.0)) < 0.25
        assert abs(snap.integrated_lufs - (-20.0)) < 0.25
        assert snap.true_peak >= snap.sample_peak

    # Gating ignores leading silence and quiet background
    sr = 48_000.0
    meter = LoudnessMeter(sr, 2)
    silence = [0.0] * 48_000
    meter.process_block([silence, silence])
    meter.process_block([silence, silence])

    quiet = _sine_wave(997.0, sr, 48_000, 0.01)
    meter.process_block([quiet, quiet])
    meter.process_block([quiet, quiet])

    tone = _sine_wave(997.0, sr, 48_000, 0.1)
    for _ in range(4):
        meter.process_block([tone, tone])
    snap = meter.snapshot()
    assert abs(snap.integrated_lufs - (-20.0)) < 0.25

    meter.reset()
    assert meter.snapshot().momentary_lufs == -144.0

    # Surround default weights (4, 5, 6 channels)
    m4 = LoudnessMeter(48_000.0, 4)
    assert m4.channel_weights() == (1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT)
    m5 = LoudnessMeter(48_000.0, 5)
    assert m5.channel_weights() == (1.0, 1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT)
    m6 = LoudnessMeter(48_000.0, 6)
    assert m6.channel_weights() == (
        1.0,
        1.0,
        1.0,
        0.0,
        SURROUND_WEIGHT,
        SURROUND_WEIGHT,
    )


def test_utility_and_pole_verification_edge_cases() -> None:
    assert abs(db_to_linear(0.0) - 1.0) < 1e-12
    assert linear_to_db_floored(0.0, -144.0) == -144.0
    assert linear_to_db_floored(1.0, -144.0) == 0.0
    assert ms_to_samples("lookahead_ms", 0.0, 50.0, 48_000.0) == 0
    assert ms_to_samples("lookahead_ms", 0.5, 50.0, 1_000.0) == 1

    with raises(EqDynamicsError) as exc_info:
        verify_biquad_poles(0.0, 1.0)
    assert exc_info.value.kind == "UnstableFilter"

    with raises(EqDynamicsError) as exc_info2:
        verify_biquad_poles(-2.5, 0.9)
    assert exc_info2.value.kind == "UnstableFilter"

    with raises(EqDynamicsError) as exc_info3:
        db_to_linear(10_000.0)
    assert exc_info3.value.kind == "OutOfRange"

    assert abs(verify_biquad_poles(0.0, -0.5) - math.sqrt(0.5)) < 1e-12
    with raises(EqDynamicsError) as exc_info4:
        verify_biquad_poles(math.nan, 0.0)
    assert exc_info4.value.kind == "UnstableFilter"

    # Empty and single-frame measure_true_peak + empty LoudnessMeter snapshot
    assert measure_true_peak([[0.0]]) == 0.0
    assert measure_true_peak([[0.5]]) == 0.5
    m_empty = LoudnessMeter(48_000.0, 1)
    snap_empty = m_empty.snapshot()
    assert snap_empty.momentary_lufs == -144.0
    assert snap_empty.integrated_lufs == -144.0
    # Partial hop (< 100 ms) snapshot uses partial window
    snap_partial = m_empty.process_block([[0.1] * 100])
    assert snap_partial.momentary_lufs > -144.0
    assert snap_partial.integrated_lufs == -144.0

    # Clone & equality checks across processors
    lim = LookaheadLimiter(48_000.0, 1)
    assert lim == lim.clone()
    gate = NoiseGate(48_000.0, 1)
    assert gate == gate.clone()
    meter = LoudnessMeter(48_000.0, 1)
    assert meter == meter.clone()
    assert lim != "not-a-limiter"
    assert gate != "not-a-gate"
    assert meter != "not-a-meter"
    assert ParametricEq(48_000.0, 1) != "not-an-eq"
    assert Compressor(48_000.0, 1) != "not-a-comp"

    # Non-enum / invalid config type guards
    with raises(EqDynamicsError):
        ParametricEq(48_000.0, 1, [EqBand(enabled="yes")])  # type: ignore[arg-type]
    with raises(EqDynamicsError):
        ParametricEq(48_000.0, 1, [EqBand(band_type="HPF")])  # type: ignore[arg-type]
    with raises(EqDynamicsError):
        ParametricEq(48_000.0, 1, [EqBand(topology="ZDF")])  # type: ignore[arg-type]
    with raises(EqDynamicsError):
        ParametricEq(48_000.0, 1, "bad")  # type: ignore[arg-type]
    with raises(EqDynamicsError):
        ParametricEq(48_000.0, 1).set_bands("bad")  # type: ignore[arg-type]
    with raises(EqDynamicsError):
        Compressor(48_000.0, 1, CompressorConfig(mode="Peak"))  # type: ignore[arg-type]
    with raises(EqDynamicsError):
        Compressor(
            48_000.0, 1, CompressorConfig(link_channels=1)  # type: ignore[arg-type]
        )
    with raises(EqDynamicsError):
        LookaheadLimiter(
            48_000.0,
            1,
            LookaheadLimiterConfig(link_channels=1),  # type: ignore[arg-type]
        )
    with raises(EqDynamicsError):
        NoiseGate(
            48_000.0, 1, NoiseGateConfig(link_channels=1)  # type: ignore[arg-type]
        )

def register_tests(suite: Suite) -> None:
    """Register all eq_dynamics tests into ``suite``."""
    register_module_tests(suite, "eq_dynamics", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
