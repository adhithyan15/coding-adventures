"""Deterministic SplitMix64 property-based tests & Warrant oracle checks (AUD03)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_restoration import (
    MAX_HUM_HARMONICS,
    MAX_SAMPLE_AMPLITUDE,
    SUBNORMAL_THRESHOLD,
    DcRemover,
    DcRemoverConfig,
    DeClicker,
    DeClickerConfig,
    DeClipper,
    DeClipperConfig,
    DeEsser,
    DeEsserConfig,
    DeHummer,
    DeHummerConfig,
    HumFrequency,
    RestorationChain,
    RestorationError,
    SpectralDenoiser,
    SpectralDenoiserConfig,
    charge_work_budget,
    flush_subnormal_abs,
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
    validate_sample_rate_int,
)

_MASK64 = 0xFFFF_FFFF_FFFF_FFFF


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG matching the Rust PBT harness."""

    def __init__(self, seed: int) -> None:
        self.state = seed & _MASK64

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def bounded(self, n: int) -> int:
        threshold = ((-n) & _MASK64) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return float(self.next_u64() >> 11) / float(1 << 53)

    def bipolar(self) -> float:
        return self.unit() * 2.0 - 1.0


def _assert_hygienic(xs: list[float]) -> None:
    for x in xs:
        assert math.isfinite(x)
        assert abs(x) <= MAX_SAMPLE_AMPLITUDE
        assert x == 0.0 or abs(x) >= SUBNORMAL_THRESHOLD
        assert not (x == 0.0 and math.copysign(1.0, x) == -1.0)


def test_pbt_dehummer_and_deesser_poles_strictly_inside_unit_circle() -> None:
    rng = SplitMix64(0xA0D3_0001_1111_2222)
    for _ in range(80):
        sr = 8_000.0 + rng.unit() * 376_000.0
        ch = 1 + rng.bounded(8)
        fundamental = HumFrequency.HZ_50 if rng.bounded(2) == 0 else HumFrequency.HZ_60
        harmonics = 1 + rng.bounded(MAX_HUM_HARMONICS)
        q = 1.0 + rng.unit() * 99.0

        hum = DeHummer(
            sr,
            ch,
            DeHummerConfig(fundamental=fundamental, harmonics=harmonics, q=q),
        )
        for idx in range(hum.stage_count()):
            r = hum.stage_max_pole_radius(idx)
            assert r is not None and r < 1.0

        max_sib = min(12_000.0, 0.49 * sr)
        if max_sib > 2_050.0:
            sib_freq = 2_000.0 + rng.unit() * (max_sib - 2_000.0)
            deess = DeEsser(
                sr,
                ch,
                DeEsserConfig(
                    sibilance_freq_hz=sib_freq,
                    q=0.5 + rng.unit() * 9.5,
                    threshold_db=-60.0 + rng.unit() * 60.0,
                    ratio=1.0 + rng.unit() * 19.0,
                    attack_ms=0.1 + rng.unit() * 99.9,
                    release_ms=5.0 + rng.unit() * 495.0,
                    max_reduction_db=rng.unit() * 24.0,
                ),
            )
            assert deess.max_pole_radius() < 1.0


def test_pbt_all_six_processors_hygiene_and_chain_equivalence() -> None:
    rng = SplitMix64(0xA0D3_3333_4444_5555)
    for _ in range(15):
        sr = (16_000.0, 44_100.0, 48_000.0, 96_000.0)[rng.bounded(4)]
        n = 256 + rng.bounded(512)
        dc_bias = rng.bipolar() * 0.4
        sig = [
            dc_bias + 0.5 * math.sin(2.0 * math.pi * 440.0 * float(i) / sr)
            for i in range(n)
        ]

        # remove_dc_mean zero-mean exactness
        zeroed, _ = remove_dc_mean(sig)
        _assert_hygienic(zeroed)
        assert abs(sum(zeroed) / float(n)) < 1e-10

        # 0.0 dB SpectralDenoiser acts as unity pass-through
        den0 = SpectralDenoiser(
            SpectralDenoiserConfig(
                sample_rate_hz=sr,
                fft_size=128,
                hop_size=32,
                reduction_db=0.0,
                freq_smoothing_bins=0,
            )
        )
        den0.capture_noise_profile([0.001] * 256)
        bypass = den0.process(zeroed)
        _assert_hygienic(bypass)
        for a, b in zip(zeroed, bypass, strict=True):
            assert abs(a - b) < 1e-6

        # RestorationChain matches sequential stage execution
        chain = RestorationChain(sr, 1)
        chain.add_dc_remover(DcRemoverConfig())
        chain.add_de_hummer(DeHummerConfig())
        chain.add_de_clicker(DeClickerConfig())
        chain.add_de_clipper(DeClipperConfig())
        chain.add_de_esser(DeEsserConfig())
        chain.add_spectral_denoiser(den0)

        chain_out = chain.process([sig])[0]
        _assert_hygienic(chain_out)

        seq = DcRemover(1, DcRemoverConfig()).process(0, sig)
        seq = DeHummer(sr, 1, DeHummerConfig()).process(0, seq)
        seq = DeClicker(DeClickerConfig()).process(seq)
        seq = DeClipper(DeClipperConfig()).process(seq)
        seq = DeEsser(sr, 1, DeEsserConfig()).process(0, seq)
        den_seq = den0.clone()
        den_seq.reset_temporal_state()
        seq = den_seq.process(seq)
        for a, b in zip(chain_out, seq, strict=True):
            assert abs(a - b) < 1e-12


def test_pbt_warrant_exact_domain_oracles() -> None:
    rng = SplitMix64(0xA0D3_7777_8888_9999)
    for _ in range(250):
        assert validate_sample_rate_int(8_000 + rng.bounded(376_001)) >= 8_000
        assert validate_channels(1 + rng.bounded(16)) >= 1
        assert validate_input_frames(rng.bounded(1_048_577)) <= 1_048_576
        assert validate_fft_size(1 << (6 + rng.bounded(8))) >= 64
        assert validate_reduction_cdb(rng.bounded(4_801)) <= 4_800
        assert validate_freq_smoothing(rng.bounded(16)) <= 15
        assert validate_click_run(1 + rng.bounded(128)) <= 128
        assert validate_clip_run(1 + rng.bounded(128)) <= 128
        assert validate_clip_threshold_milli(100 + rng.bounded(901)) >= 100
        assert validate_hum_harmonics(1 + rng.bounded(10)) <= 10
        assert validate_deess_freq_hz(2_000 + rng.bounded(10_001), 48_000) >= 2_000
        assert validate_deess_ratio_centi(100 + rng.bounded(1_901)) >= 100
        assert validate_dc_pole_bps(9_500 + rng.bounded(500)) >= 9_500
        rem = rng.bounded(257)
        u = rng.bounded(257)
        try:
            assert charge_work_budget(rem, u) == rem - u
        except RestorationError as err:
            assert u > rem and err.kind == "LimitExceeded"
        assert flush_subnormal_abs(0, rng.bounded(100)) == 0


def register_tests(suite: Suite) -> None:
    """Register all PBT tests."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
