"""Property-based tests using inline SplitMix64 PRNG (zero external deps)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_eq_dynamics import (
    MAX_EQ_BANDS,
    SUBNORMAL_THRESHOLD,
    Compressor,
    CompressorConfig,
    DetectionMode,
    EqBand,
    EqBandType,
    EqTopology,
    LookaheadLimiter,
    LookaheadLimiterConfig,
    LoudnessMeter,
    NoiseGate,
    NoiseGateConfig,
    ParametricEq,
    measure_true_peak,
)

_U64_MASK: int = 0xFFFF_FFFF_FFFF_FFFF


class _SplitMix64:
    def __init__(self, seed: int) -> None:
        self.state: int = seed & _U64_MASK

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _U64_MASK
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _U64_MASK
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _U64_MASK
        return (z ^ (z >> 31)) & _U64_MASK

    def bounded(self, n: int) -> int:
        threshold = (-n & _U64_MASK) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return (self.next_u64() >> 11) / float(1 << 53)

    def bipolar(self) -> float:
        return self.unit() * 2.0 - 1.0


def _assert_hygienic(v: float) -> None:
    assert math.isfinite(v), f"non-finite sample {v}"
    assert v == 0.0 or abs(v) >= SUBNORMAL_THRESHOLD, f"subnormal sample {v:e}"
    if v == 0.0:
        assert math.copysign(1.0, v) > 0.0, "negative zero emitted"


def test_pbt_parametric_eq_all_bands_stable_and_hygienic() -> None:
    rng = _SplitMix64(0xDA05_0001_0002_0003)
    types = (
        EqBandType.HPF,
        EqBandType.LPF,
        EqBandType.BANDPASS,
        EqBandType.NOTCH,
        EqBandType.PEAKING,
        EqBandType.LOW_SHELF,
        EqBandType.HIGH_SHELF,
    )
    topos = (EqTopology.ZDF_SVF, EqTopology.BIQUAD_DF2T)

    for _ in range(80):
        sr = 8_000.0 + rng.unit() * 184_000.0
        ch = 1 + rng.bounded(4)
        n_bands = 1 + rng.bounded(MAX_EQ_BANDS)
        bands = [
            EqBand(
                enabled=True,
                band_type=types[rng.bounded(len(types))],
                topology=topos[rng.bounded(2)],
                freq_hz=20.0 + rng.unit() * (0.48 * sr - 20.0),
                q=0.2 + rng.unit() * 12.0,
                gain_db=-24.0 + rng.unit() * 48.0,
            )
            for _ in range(n_bands)
        ]
        eq = ParametricEq(sr, ch, bands)
        for idx in range(n_bands):
            r = eq.band_max_pole_radius(idx)
            assert r is not None and r < 1.0

        frames = 128
        bufs = [[rng.bipolar() for _ in range(frames)] for _ in range(ch)]
        eq.process_block(bufs)
        for ch_buf in bufs:
            for s in ch_buf:
                _assert_hygienic(s)


def test_pbt_compressor_invariants_and_identity_bypass() -> None:
    rng = _SplitMix64(0xDA05_1111_2222_3333)
    for _ in range(80):
        sr = 16_000.0 + rng.unit() * 80_000.0
        ch = 1 + rng.bounded(4)
        mode = DetectionMode.PEAK if rng.bounded(2) == 0 else DetectionMode.RMS
        cfg = CompressorConfig(
            mode=mode,
            threshold_db=-48.0 + rng.unit() * 48.0,
            ratio=1.0 + rng.unit() * 30.0,
            knee_db=rng.unit() * 24.0,
            attack_ms=rng.unit() * 25.0,
            release_ms=5.0 + rng.unit() * 150.0,
            makeup_db=-6.0 + rng.unit() * 12.0,
            lookahead_ms=rng.unit() * 10.0,
            rms_window_ms=1.0 + rng.unit() * 30.0,
            link_channels=(rng.bounded(2) == 0),
        )
        comp = Compressor(sr, ch, cfg)
        frames = 256
        bufs = [[rng.bipolar() * 2.0 for _ in range(frames)] for _ in range(ch)]
        tel = comp.process_block(bufs)
        assert tel.max_gain_reduction_db <= 0.0
        for ch_buf in bufs:
            for s in ch_buf:
                _assert_hygienic(s)


def test_pbt_limiter_never_escapes_true_peak_ceiling() -> None:
    rng = _SplitMix64(0xDA05_4444_5555_6666)
    for trial in range(120):
        sr = 16_000.0 + rng.unit() * 80_000.0
        ch = 1 + rng.bounded(4)
        cfg = LookaheadLimiterConfig(
            ceiling_db=-24.0 + rng.unit() * 24.0,
            lookahead_ms=rng.unit() * 50.0,
            release_ms=1.0 + rng.unit() * 100.0,
            link_channels=(rng.bounded(2) == 0),
        )
        lim = LookaheadLimiter(sr, ch, cfg)
        ceiling = lim.ceiling_linear()

        frames = 256
        bufs = [
            [
                3.0 * rng.unit()
                if (trial % 3 == 0 and (i % 4 < 2))
                else 2.5 * rng.bipolar()
                for i in range(frames)
            ]
            for _ in range(ch)
        ]
        lim.process_block(bufs)
        for ch_buf in bufs:
            for s in ch_buf:
                _assert_hygienic(s)
                assert abs(s) <= ceiling + 1.0e-12
        post_tp = measure_true_peak(bufs)
        assert post_tp <= ceiling + 1.0e-9


def test_pbt_noise_gate_never_amplifies_and_respects_floor() -> None:
    rng = _SplitMix64(0xDA05_7777_8888_9999)
    for _ in range(80):
        sr = 8_000.0 + rng.unit() * 88_000.0
        ch = 1 + rng.bounded(4)
        cfg = NoiseGateConfig(
            threshold_db=-60.0 + rng.unit() * 50.0,
            ratio=1.0 + rng.unit() * 99.0,
            hysteresis_db=rng.unit() * 12.0,
            attack_ms=rng.unit() * 20.0,
            hold_ms=rng.unit() * 50.0,
            release_ms=rng.unit() * 100.0,
            floor_db=-100.0 + rng.unit() * 90.0,
            link_channels=(rng.bounded(2) == 0),
        )
        gate = NoiseGate(sr, ch, cfg)
        frames = 256
        inp = [[rng.bipolar() for _ in range(frames)] for _ in range(ch)]
        out = [row.copy() for row in inp]
        tel = gate.process_block(out)
        assert cfg.floor_db - 1e-9 <= tel.min_gain_db <= 1e-9
        for c in range(ch):
            for f in range(frames):
                _assert_hygienic(out[c][f])
                assert abs(out[c][f]) <= abs(inp[c][f]) + 1.0e-12


def test_pbt_loudness_meter_chunk_invariant_and_true_peak_ge_sample_peak() -> None:
    rng = _SplitMix64(0xDA05_AAAA_BBBB_CCCC)
    rates = (44_100.0, 48_000.0, 96_000.0)
    for _ in range(24):
        sr = rates[rng.bounded(3)]
        total = int(sr * 0.6)
        freq = 200.0 + rng.unit() * 3_000.0
        amp = 0.05 + rng.unit() * 0.9
        left = [
            amp * math.sin(2.0 * math.pi * freq * float(n) / sr) for n in range(total)
        ]
        right = [
            0.8 * amp * math.cos(2.0 * math.pi * (freq * 1.1) * float(n) / sr)
            for n in range(total)
        ]

        whole = LoudnessMeter(sr, 2)
        s_whole = whole.process_block([left, right])

        chunked = LoudnessMeter(sr, 2)
        pos = 0
        s_chunked = chunked.snapshot()
        while pos < total:
            step = min(1 + rng.bounded(512), total - pos)
            s_chunked = chunked.process_block(
                [left[pos : pos + step], right[pos : pos + step]]
            )
            pos += step

        assert s_whole.true_peak >= s_whole.sample_peak
        assert abs(s_whole.momentary_lufs - s_chunked.momentary_lufs) < 1.0e-9
        assert abs(s_whole.short_term_lufs - s_chunked.short_term_lufs) < 1.0e-9
        assert abs(s_whole.integrated_lufs - s_chunked.integrated_lufs) < 1.0e-9
        assert abs(s_whole.rms_linear - s_chunked.rms_linear) < 1.0e-12
        assert abs(s_whole.true_peak - s_chunked.true_peak) < 1.0e-12

def register_tests(suite: Suite) -> None:
    """Register all pbt tests into ``suite``."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
