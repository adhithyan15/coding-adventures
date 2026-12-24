"""Unit tests for audio-spectral-editor (AUD04)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_spectral_editor import (
    AudioRegion,
    ChannelWeights,
    KWeightingFilter,
    LoudnessConfig,
    OnsetConfig,
    SpectralConfig,
    SpectralMask,
    SpectralRegion,
    SpectralSpotHeal,
    TruncateSilenceConfig,
    WindowType,
    apply_spectral_masks,
    apply_spectral_masks_block,
    apply_spectral_masks_block_inplace,
    apply_spot_heal,
    apply_spot_heal_block,
    find_clipping,
    find_clipping_mono,
    find_onsets,
    find_onsets_simple,
    find_silence_mono,
    find_sound_mono,
    hpss,
    measure_loudness,
    measure_true_peak_4x,
    normalize_lufs,
    normalize_lufs_inplace,
    phase_correlation,
    resolve_channel_weights,
    spectral_freeze,
    spectral_morph,
    truncate_silence_mono,
)


def test_spectral_mask_attenuates_only_selected_band_and_time() -> None:
    sr = 48_000.0
    n = 4_096
    sig = [
        0.4 * math.sin(2.0 * math.pi * 500.0 * i / sr)
        + 0.4 * math.sin(2.0 * math.pi * 4_000.0 * i / sr)
        for i in range(n)
    ]
    cfg = SpectralConfig(
        sample_rate_hz=sr,
        fft_size=512,
        hop_size=128,
        window=WindowType.HANN,
    )
    reg = SpectralRegion.new(1_024, 3_072, 3_500.0, 4_500.0, 4, 2, sr)
    mask = SpectralMask.new(reg, -48.0)
    out = apply_spectral_masks(sig, cfg, [mask])

    outside_rms = math.sqrt(
        sum((sig[i] - out[i]) ** 2 for i in range(512)) / 512.0
    )
    assert outside_rms < 1.0e-3

    err_vs_500 = sum(
        (out[i] - 0.4 * math.sin(2.0 * math.pi * 500.0 * i / sr)) ** 2
        for i in range(1_536, 2_560)
    ) / float(2_560 - 1_536)
    assert math.sqrt(err_vs_500) < 0.02

    # Multi-channel block & in-place parity
    block_out = apply_spectral_masks_block([sig, sig], cfg, [mask])
    assert block_out[0] == out and block_out[1] == out
    inplace_buf = [list(sig), list(sig)]
    apply_spectral_masks_block_inplace(inplace_buf, cfg, [mask])
    assert inplace_buf[0] == out and inplace_buf[1] == out

    # Unity pass-through across window types
    for w_type in (
        WindowType.RECTANGULAR,
        WindowType.HAMMING,
        WindowType.BLACKMAN,
    ):
        w_cfg = SpectralConfig(
            sample_rate_hz=sr, fft_size=128, hop_size=32, window=w_type
        )
        reg_u = SpectralRegion.new(0, 512, 100.0, 1_000.0, 0, 0, sr)
        unity = apply_spectral_masks(
            sig[:512], w_cfg, [SpectralMask.new(reg_u, 0.0)]
        )
        max_diff = max(abs(a - b) for a, b in zip(sig[:512], unity, strict=True))
        assert max_diff < 1.0e-9


def test_spectral_spot_heal_removes_localized_squeak_from_background() -> None:
    sr = 48_000.0
    n = 4_096
    clean = [0.3 * math.sin(2.0 * math.pi * 440.0 * i / sr) for i in range(n)]
    dirty = [
        clean[i]
        + (
            0.6 * math.sin(2.0 * math.pi * 3_000.0 * i / sr)
            if 1_500 <= i < 2_500
            else 0.0
        )
        for i in range(n)
    ]
    cfg = SpectralConfig(
        sample_rate_hz=sr, fft_size=512, hop_size=128, window=WindowType.HANN
    )
    reg = SpectralRegion.new(1_300, 2_700, 2_500.0, 3_500.0, 4, 2, sr)
    heal = SpectralSpotHeal.new(reg, 4, 1.0)
    healed = apply_spot_heal(dirty, cfg, [heal])

    dirty_err = sum((dirty[i] - clean[i]) ** 2 for i in range(1_500, 2_500))
    healed_err = sum((healed[i] - clean[i]) ** 2 for i in range(1_500, 2_500))
    assert healed_err < dirty_err * 0.05

    block_healed = apply_spot_heal_block([dirty], cfg, [heal])
    assert block_healed[0] == healed
    # strength=0.0, empty heals, tiny 1-sample/1-Hz region, and full-region spot heal
    assert len(apply_spot_heal(dirty, cfg, [])) == n
    assert len(apply_spot_heal(dirty, cfg, [SpectralSpotHeal.new(reg, 2, 0.0)])) == n
    tiny_reg = SpectralRegion.new(100, 101, 500.0, 501.0, 2, 1, sr)
    tiny_heal = [SpectralSpotHeal.new(tiny_reg, 2, 1.0)]
    assert len(apply_spot_heal(dirty[:512], cfg, tiny_heal)) == 512
    # Silent hole in middle of tone exercises zero-mag phase reconstruction
    hole = list(clean[:1_024])
    for i in range(400, 600):
        hole[i] = 0.0
    hole_reg = SpectralRegion.new(420, 580, 0.0, sr * 0.5, 2, 1, sr)
    cfg_hole = SpectralConfig(fft_size=128, hop_size=32)
    healed_hole = apply_spot_heal(
        hole, cfg_hole, [SpectralSpotHeal.new(hole_reg, 2, 1.0)]
    )
    assert len(healed_hole) == 1_024
    # Full-range region exercises sentinel_ring skip
    full_reg = SpectralRegion.new(0, 512, 0.0, sr * 0.5, 0, 0, sr)
    full_heal = [SpectralSpotHeal.new(full_reg, 1, 1.0)]
    assert len(apply_spot_heal(clean[:512], cfg_hole, full_heal)) == 512


def test_spectral_freeze_morph_and_hpss() -> None:
    sr = 48_000.0
    n = 2_048
    tone_440 = [0.4 * math.sin(2.0 * math.pi * 440.0 * i / sr) for i in range(n)]
    tone_880 = [0.4 * math.sin(2.0 * math.pi * 880.0 * i / sr) for i in range(n)]
    cfg = SpectralConfig(sample_rate_hz=sr, fft_size=256, hop_size=64)

    frozen = spectral_freeze(tone_440, cfg, freeze_frame=1_024, output_frames=1_024)
    assert len(frozen) == 1_024
    assert math.sqrt(sum(x * x for x in frozen[128:-128]) / 768.0) > 0.1

    m0 = spectral_morph(tone_440, tone_880, cfg, mix=0.0)
    m1 = spectral_morph(tone_440, tone_880, cfg, mix=1.0)
    m_mid = spectral_morph(tone_440, tone_880, cfg, mix=0.5)
    m_anti = spectral_morph(tone_440, [-x for x in tone_440], cfg, mix=0.5)
    m_sil_a = spectral_morph([0.0] * n, tone_880, cfg, mix=0.5)
    m_sil_b = spectral_morph(tone_440, [0.0] * n, cfg, mix=0.5)
    m_sil_both = spectral_morph([0.0] * n, [0.0] * n, cfg, mix=0.5)
    assert max(abs(a - b) for a, b in zip(m0, tone_440, strict=True)) < 1.0e-9
    assert max(abs(a - b) for a, b in zip(m1, tone_880, strict=True)) < 1.0e-9
    assert len(m_mid) == n and len(m_anti) == n
    assert len(m_sil_a) == n and len(m_sil_b) == n
    assert all(x == 0.0 for x in m_sil_both)

    # Steady tone + impulse click separated by HPSS
    mixed = list(tone_440)
    mixed[1_000] += 0.9
    harm, perc = hpss(mixed, cfg, kernel_time=9, kernel_freq=9, margin=1.0)
    assert len(harm) == n and len(perc) == n
    # Harmonic + percussive reconstructs input cleanly when margin == 1.0
    reconstructed = [h + p for h, p in zip(harm, perc, strict=True)]
    assert max(abs(a - b) for a, b in zip(reconstructed, mixed, strict=True)) < 1.0e-6
    assert abs(perc[1_000]) > abs(perc[300]) * 3.0


def test_finders_silence_sound_clipping_phase_and_onsets() -> None:
    sr = 48_000.0
    sig = [0.0] * 24_000
    for i in range(2_400, 7_200):
        sig[i] = 0.5 * math.sin(2.0 * math.pi * 220.0 * i / sr + 0.5)
    for i in range(14_400, 21_600):
        sig[i] = 0.8 * math.sin(2.0 * math.pi * 440.0 * i / sr + 0.5)

    sil = find_silence_mono(sig, sr, -40.0, 40.0)
    assert len(sil) == 3
    assert (sil[1].start_frame, sil[1].end_frame) == (7_200, 14_400)
    assert sil[1].len_frames() == 7_200
    assert abs(sil[1].duration_ms(sr) - 150.0) < 1.0e-9
    assert AudioRegion(0, 10, 0.0, -120.0).duration_ms(0.0) == 0.0

    snd = find_sound_mono(sig, sr, -40.0, 50.0)
    assert len(snd) == 2
    assert len(find_sound_mono([0.5] * 256, sr, -40.0, 0.0)) == 1
    assert len(find_silence_mono([0.0] * 256, sr, -40.0, 0.0)) == 1

    clip_buf = [0.2] * 32
    for i in range(4, 9):
        clip_buf[i] = 0.95
    for i in range(12, 16):
        clip_buf[i] = -0.98
    clips = find_clipping([clip_buf], 0.9, 3)
    assert len(clips) == 2
    assert (clips[0].start_frame, clips[0].end_frame, clips[0].polarity) == (4, 9, 1)
    assert (clips[1].start_frame, clips[1].end_frame, clips[1].polarity) == (12, 16, -1)
    assert find_clipping_mono(clip_buf, 0.9, 3) == clips

    left = [math.sin(2.0 * math.pi * 100.0 * i / sr) for i in range(1_024)]
    r_inv = [-x for x in left]
    r_quad = [math.cos(2.0 * math.pi * 100.0 * i / sr) for i in range(1_024)]
    assert abs(phase_correlation(left, left) - 1.0) < 1.0e-12
    assert abs(phase_correlation(left, r_inv) + 1.0) < 1.0e-12
    assert abs(phase_correlation(left, r_quad)) < 0.05

    onsets = find_onsets_simple(sig, sr)
    assert len(onsets) >= 1
    onsets_hi = find_onsets(sig, 384_000.0, OnsetConfig())
    assert len(onsets_hi) >= 1
    assert find_onsets([0.0] * 2_048, sr) == []
    short_onsets = find_onsets([0.2] * 128, sr)
    assert len(short_onsets) == 1 and short_onsets[0].start_frame == 0
    exact_fft_onsets = find_onsets(
        [0.2] * 256, sr, OnsetConfig(fft_size=256, hop_size=128)
    )
    assert len(exact_fft_onsets) == 1

    # No-silence input preserves all frames in truncate_silence
    tone_short = [0.5 * math.sin(2.0 * math.pi * 440.0 * i / sr) for i in range(1_024)]
    assert len(truncate_silence_mono(tone_short, TruncateSilenceConfig())) == 1_024
    # Hard truncate to 0 ms retained silence
    sig_gap = [0.5] * 1_000 + [0.0] * 12_000 + [0.5] * 1_000
    trunc_zero = truncate_silence_mono(
        sig_gap,
        TruncateSilenceConfig(
            sample_rate_hz=sr,
            min_silence_ms=100.0,
            max_retained_silence_ms=0.0,
            crossfade_ms=0.0,
        ),
    )
    assert len(trunc_zero) == 2_000


def test_truncate_silence_hard_and_compressed_modes() -> None:
    sr = 48_000.0
    sig = [0.0] * 24_000
    for i in range(4_800):
        sig[i] = 0.5 * math.sin(2.0 * math.pi * 440.0 * i / sr + 0.5)
    for i in range(19_200, 24_000):
        sig[i] = 0.5 * math.sin(2.0 * math.pi * 440.0 * i / sr + 0.5)

    hard = truncate_silence_mono(
        sig,
        TruncateSilenceConfig(
            sample_rate_hz=sr,
            threshold_db=-40.0,
            min_silence_ms=100.0,
            max_retained_silence_ms=20.0,
            compression_ratio=None,
            crossfade_ms=2.0,
        ),
    )
    assert len(hard) == 10_560

    compressed = truncate_silence_mono(
        sig,
        TruncateSilenceConfig(
            sample_rate_hz=sr,
            threshold_db=-40.0,
            min_silence_ms=100.0,
            max_retained_silence_ms=20.0,
            compression_ratio=3.0,
            crossfade_ms=2.0,
        ),
    )
    assert len(compressed) == 14_400


def test_bs1770_4_loudness_calibration_gating_surround_lra_and_true_peak() -> None:
    sr = 48_000.0
    frames = 48_000 * 4
    mono_0db = [math.sin(2.0 * math.pi * 1_000.0 * i / sr) for i in range(frames)]

    r1 = measure_loudness([mono_0db], LoudnessConfig())
    assert r1.integrated_lufs is not None
    assert abs(r1.integrated_lufs - (-3.0036)) < 0.05
    assert r1.short_term_max_lufs is not None
    assert r1.lra_lu < 0.2

    r2 = measure_loudness([mono_0db, mono_0db], LoudnessConfig())
    assert r2.integrated_lufs is not None
    assert abs(r2.integrated_lufs - 0.0067) < 0.05

    silent = [0.0] * frames
    r_front = measure_loudness(
        [mono_0db, silent, silent, silent], LoudnessConfig()
    )
    r_surr = measure_loudness(
        [silent, silent, silent, mono_0db], LoudnessConfig()
    )
    assert r_surr.integrated_lufs is not None and r_front.integrated_lufs is not None
    delta = r_surr.integrated_lufs - r_front.integrated_lufs
    assert abs(delta - 10.0 * math.log10(1.41)) < 0.05

    assert resolve_channel_weights(6, ChannelWeights.itu_51_with_lfe()) == [
        1.0,
        1.0,
        1.0,
        0.0,
        1.41,
        1.41,
    ]
    assert resolve_channel_weights(2, ChannelWeights.custom([1.0, 0.5])) == [1.0, 0.5]

    # Relative -10 LU gate
    gated_sig = [
        (1.0 if i < frames // 2 else 0.03) * math.sin(2.0 * math.pi * 1_000.0 * i / sr)
        for i in range(frames)
    ]
    r_gated = measure_loudness([gated_sig], LoudnessConfig())
    assert r_gated.integrated_lufs is not None and r_gated.integrated_lufs > -4.0

    # 4x True-Peak inter-sample overshoot detection
    isp = [math.cos(math.pi * 0.25 + math.pi * 0.5 * i) for i in range(128)]
    sample_peak = max(abs(x) for x in isp)
    tp = measure_true_peak_4x([isp])
    assert sample_peak < 0.72 and tp > 0.95

    # normalize_lufs respects true_peak_ceiling_dbtp and hits target when ceiling allows
    quiet_tone = [x * 0.1 for x in mono_0db]
    norm_tp = normalize_lufs([quiet_tone], LoudnessConfig(), -1.0, -3.0)
    post_tp = measure_loudness([norm_tp[0]], LoudnessConfig())
    assert (
        post_tp.true_peak_dbtp is not None
        and post_tp.true_peak_dbtp <= -3.0 + 1.0e-6
    )

    norm_target = normalize_lufs([quiet_tone], LoudnessConfig(), -14.0, -1.0)
    post_target = measure_loudness([norm_target[0]], LoudnessConfig())
    assert post_target.integrated_lufs is not None
    assert abs(post_target.integrated_lufs - (-14.0)) < 0.05

    inplace_buf = [list(quiet_tone)]
    post_inplace = normalize_lufs_inplace(inplace_buf, LoudnessConfig(), -14.0, -1.0)
    assert post_inplace.integrated_lufs is not None
    assert abs(post_inplace.integrated_lufs - (-14.0)) < 0.05

    # Non-48kHz KWeightingFilter + reset + short clip / silent loudness
    kf = KWeightingFilter(44_100.0, 2)
    assert kf.sample_rate_hz() == 44_100.0
    y0 = kf.process_sample(0, 0.5)
    kf.reset()
    assert kf.process_sample(0, 0.5) == y0

    short_report = measure_loudness([[0.2] * 512], LoudnessConfig())
    assert short_report.integrated_lufs is not None
    assert short_report.short_term_max_lufs is None
    assert short_report.lra_lu == 0.0
    sil_report = measure_loudness([[0.0] * 512], LoudnessConfig())
    assert sil_report.integrated_lufs is None
    assert sil_report.true_peak_dbtp is None
    # 5-ch auto weights
    assert resolve_channel_weights(5, ChannelWeights.auto()) == [
        1.0,
        1.0,
        1.0,
        1.41,
        1.41,
    ]


def register_tests(suite: Suite) -> None:
    """Register all unit tests."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
