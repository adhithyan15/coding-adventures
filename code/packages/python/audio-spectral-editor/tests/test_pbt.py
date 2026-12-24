"""Deterministic SplitMix64 property-based tests & Warrant oracle checks (AUD04)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_spectral_editor import (
    MAX_CHANNELS,
    MAX_FEATHER_BINS,
    MAX_FEATHER_FRAMES,
    MAX_INPUT_FRAMES,
    MAX_MASKS,
    MAX_OUTPUT_FRAMES,
    MAX_SAMPLE_AMPLITUDE,
    MAX_SPOT_RADIUS,
    SUBNORMAL_THRESHOLD,
    ChannelWeights,
    KWeightingFilter,
    LoudnessConfig,
    SpectralConfig,
    SpectralEditorError,
    SpectralMask,
    SpectralRegion,
    SpectralSpotHeal,
    TruncateSilenceConfig,
    apply_spectral_masks,
    apply_spot_heal,
    charge_work_budget,
    find_clipping_mono,
    find_silence_mono,
    find_sound_mono,
    flush_subnormal_abs,
    measure_loudness,
    normalize_lufs,
    phase_correlation,
    truncate_silence_mono,
    validate_channels,
    validate_clip_threshold_milli,
    validate_feather_bins,
    validate_feather_frames,
    validate_input_frames,
    validate_mask_count,
    validate_mask_gain_cdb,
    validate_min_run,
    validate_output_frames,
    validate_sample_rate_int,
    validate_spectral_region_frames,
    validate_spot_radius,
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


def test_pbt_k_weighting_poles_strictly_inside_unit_circle_across_rates() -> None:
    rng = SplitMix64(0xA0D4_0001_2222_3333)
    for _ in range(200):
        sr = 8_000.0 + rng.unit() * 376_000.0
        ch = 1 + rng.bounded(MAX_CHANNELS)
        kf = KWeightingFilter(sr, ch)
        assert kf.stage1_coeffs().max_pole_radius < 1.0
        assert kf.stage2_coeffs().max_pole_radius < 1.0
    kf48 = KWeightingFilter(48_000.0, 6)
    assert kf48.stage1_coeffs().max_pole_radius < 1.0
    assert kf48.stage2_coeffs().max_pole_radius < 1.0


def test_pbt_phase_correlation_bounded_and_symmetric() -> None:
    rng = SplitMix64(0xA0D4_1111_4444_5555)
    for _ in range(100):
        n = 32 + rng.bounded(512)
        l_ch = [rng.bipolar() * 0.9 for _ in range(n)]
        r_ch = [rng.bipolar() * 0.9 for _ in range(n)]
        c_lr = phase_correlation(l_ch, r_ch)
        c_rl = phase_correlation(r_ch, l_ch)
        assert math.isfinite(c_lr) and -1.0 <= c_lr <= 1.0
        assert abs(c_lr - c_rl) < 1.0e-12
        inv_l = [-x for x in l_ch]
        assert phase_correlation(l_ch, inv_l) <= -0.999_999


def test_pbt_spectral_edit_finders_truncate_and_loudness_hygienic_invariants() -> None:
    rng = SplitMix64(0xA0D4_7777_8888_9999)
    for _ in range(12):
        sr = (16_000.0, 44_100.0, 48_000.0, 96_000.0)[rng.bounded(4)]
        n = 4_096 + rng.bounded(4_096)
        amp = 0.05 + rng.unit() * 0.6
        freq = 200.0 + rng.unit() * 2_000.0
        gap_start = n // 3
        gap_end = gap_start + int(sr * 0.04)
        sig = [
            0.0
            if gap_start <= i < gap_end
            else amp * math.sin(2.0 * math.pi * freq * i / sr)
            for i in range(n)
        ]

        cfg = SpectralConfig(sample_rate_hz=sr, fft_size=256, hop_size=64)
        reg = SpectralRegion.new(
            0,
            n // 2,
            100.0,
            min(4_000.0, sr * 0.4),
            rng.bounded(8),
            rng.bounded(4),
            sr,
        )

        unity = apply_spectral_masks(sig, cfg, [SpectralMask.new(reg, 0.0)])
        assert len(unity) == n
        _assert_hygienic(unity)
        assert max(abs(a - b) for a, b in zip(sig, unity, strict=True)) < 1.0e-9

        healed = apply_spot_heal(
            sig, cfg, [SpectralSpotHeal.new(reg, 1 + rng.bounded(4), 0.75)]
        )
        assert len(healed) == n
        _assert_hygienic(healed)

        assert find_silence_mono(sig, sr, -40.0, 15.0)
        assert find_sound_mono(sig, sr, -40.0, 10.0)
        clips = find_clipping_mono(sig, 0.5, 1)
        for c in clips:
            assert c.start_frame < c.end_frame <= n

        trunc = truncate_silence_mono(
            sig,
            TruncateSilenceConfig(
                sample_rate_hz=sr,
                threshold_db=-40.0,
                min_silence_ms=15.0,
                max_retained_silence_ms=5.0,
                compression_ratio=None,
                crossfade_ms=2.0,
            ),
        )
        assert len(trunc) <= MAX_OUTPUT_FRAMES and len(trunc) <= n
        _assert_hygienic(trunc)

        ceiling_dbtp = -1.5
        norm = normalize_lufs(
            [sig],
            LoudnessConfig(sample_rate_hz=sr, channel_weights=ChannelWeights.AUTO),
            -14.0,
            ceiling_dbtp,
        )
        _assert_hygienic(norm[0])
        post = measure_loudness(
            [norm[0]],
            LoudnessConfig(sample_rate_hz=sr, channel_weights=ChannelWeights.AUTO),
        )
        if post.true_peak_dbtp is not None:
            assert post.true_peak_dbtp <= ceiling_dbtp + 1.0e-6


def test_pbt_warrant_exact_domain_oracles() -> None:
    rng = SplitMix64(0xA0D4_9999_AAAA_BBBB)
    for _ in range(250):
        assert validate_sample_rate_int(8_000 + rng.bounded(376_001)) >= 8_000
        assert validate_channels(1 + rng.bounded(MAX_CHANNELS)) >= 1
        assert (
            validate_input_frames(rng.bounded(MAX_INPUT_FRAMES + 1))
            <= MAX_INPUT_FRAMES
        )
        assert (
            validate_output_frames(rng.bounded(MAX_OUTPUT_FRAMES + 1))
            <= MAX_OUTPUT_FRAMES
        )
        assert validate_mask_count(rng.bounded(MAX_MASKS + 1)) <= MAX_MASKS
        assert (
            validate_feather_bins(rng.bounded(MAX_FEATHER_BINS + 1))
            <= MAX_FEATHER_BINS
        )
        assert (
            validate_feather_frames(rng.bounded(MAX_FEATHER_FRAMES + 1))
            <= MAX_FEATHER_FRAMES
        )
        assert validate_spot_radius(1 + rng.bounded(MAX_SPOT_RADIUS)) >= 1
        assert (
            -9_600 <= validate_mask_gain_cdb(-9_600 + rng.bounded(12_001)) <= 2_400
        )
        assert 100 <= validate_clip_threshold_milli(100 + rng.bounded(901)) <= 1_000
        assert validate_min_run(1 + rng.bounded(MAX_INPUT_FRAMES)) >= 1

        total = 2 + rng.bounded(1_000)
        sf = rng.bounded(total - 1)
        ef = sf + 1 + rng.bounded(total - sf)
        assert validate_spectral_region_frames(sf, ef, total) == ef - sf

        rem = rng.bounded(257)
        u = rng.bounded(257)
        try:
            assert charge_work_budget(rem, u) == rem - u
        except SpectralEditorError as err:
            assert u > rem and err.kind == "LimitExceeded"

        assert flush_subnormal_abs(0, rng.bounded(100)) == 0
        val = rng.bounded(100)
        thresh = rng.bounded(100)
        assert flush_subnormal_abs(val, thresh) == (0 if val < thresh else val)


def register_tests(suite: Suite) -> None:
    """Register all PBT tests."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
