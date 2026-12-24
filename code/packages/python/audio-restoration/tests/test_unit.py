"""Unit tests for audio-restoration (AUD03)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_restoration import (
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
    HumFrequency,
    PhaseRepair,
    PhaseRepairConfig,
    RestorationChain,
    SpectralDenoiser,
    SpectralDenoiserConfig,
    remove_dc_mean,
    repair_stereo_phase,
)


def test_dc_remover_and_phase_repair() -> None:
    sr = 48_000.0
    dc_sig = [
        0.4 + 0.2 * math.sin(2.0 * math.pi * 440.0 * i / sr) for i in range(4_000)
    ]
    dc = DcRemover(1, DcRemoverConfig(pole_r=0.995))
    assert dc.pole_r() == 0.995 and dc.channels() == 1
    out = dc.process(0, dc_sig)
    tail_mean = sum(out[-1000:]) / 1000.0
    assert abs(tail_mean) < 0.02
    dc.reset()
    dc.process_inplace(0, out)

    cleaned, removed = remove_dc_mean(dc_sig)
    assert abs(removed - 0.4) < 0.01
    assert abs(sum(cleaned) / float(len(cleaned))) < 1e-12

    # Stereo polarity inversion + 5-frame delay repair
    left = [0.4 * math.sin(2.0 * math.pi * 500.0 * i / sr) for i in range(512)]
    right = [0.0] * 5 + [-left[i] for i in range(512 - 5)]
    pr = PhaseRepair(PhaseRepairConfig(max_delay_frames=16, auto_polarity=True))
    l_fix, r_fix = pr.process(left, right)
    assert pr.last_polarity_inverted() is True
    assert pr.last_detected_lag() == -5
    err = sum(abs(l_fix[i] - r_fix[i]) for i in range(16, 480))
    assert err < 1e-9
    l_fix2, r_fix2 = repair_stereo_phase(left, right, max_delay_frames=16)
    assert l_fix2 == l_fix and r_fix2 == r_fix


def test_dehummer_and_deesser() -> None:
    sr = 48_000.0
    n = 4_096
    # 60.5 Hz drifting hum + 120 Hz harmonic
    hum_sig = [
        0.4 * math.sin(2.0 * math.pi * 60.5 * i / sr)
        + 0.2 * math.sin(2.0 * math.pi * 121.0 * i / sr)
        + 0.3 * math.sin(2.0 * math.pi * 1000.0 * i / sr)
        for i in range(n)
    ]
    hum = DeHummer(
        sr,
        1,
        DeHummerConfig(
            fundamental=HumFrequency.HZ_60,
            harmonics=4,
            q=25.0,
            adaptive_tracking=True,
        ),
    )
    assert hum.sample_rate_hz() == sr and hum.channels() == 1
    assert hum.stage_count() == 4
    r0 = hum.stage_max_pole_radius(0)
    assert r0 is not None and r0 < 1.0
    assert hum.stage_max_pole_radius(99) is None
    out_hum = hum.process(0, hum_sig)
    assert abs(hum.tracked_fundamental_hz() - 60.5) <= 0.3
    rms_in = math.sqrt(sum(x * x for x in hum_sig[n // 2 :]) / (n // 2))
    rms_out = math.sqrt(sum(x * x for x in out_hum[n // 2 :]) / (n // 2))
    assert rms_out < rms_in * 0.75
    hum.reset()
    hum.process_inplace(0, out_hum)

    # DeEsser: preserves 200 Hz, attenuates 6500 Hz sibilance
    deess = DeEsser(
        sr,
        1,
        DeEsserConfig(
            sibilance_freq_hz=6_500.0,
            threshold_db=-24.0,
            ratio=8.0,
            attack_ms=1.0,
            release_ms=30.0,
        ),
    )
    assert deess.max_pole_radius() < 1.0
    assert deess.config().sibilance_freq_hz == 6_500.0
    low_tone = [0.5 * math.sin(2.0 * math.pi * 200.0 * i / sr) for i in range(n)]
    out_low = deess.process(0, low_tone)
    rms_li = math.sqrt(sum(x * x for x in low_tone[n // 2 :]) / (n // 2))
    rms_lo = math.sqrt(sum(x * x for x in out_low[n // 2 :]) / (n // 2))
    assert abs(rms_li - rms_lo) < 0.01

    deess.reset()
    sib = [0.5 * math.sin(2.0 * math.pi * 6_500.0 * i / sr) for i in range(n)]
    out_sib = deess.process(0, sib)
    rms_si = math.sqrt(sum(x * x for x in sib[n // 2 :]) / (n // 2))
    rms_so = math.sqrt(sum(x * x for x in out_sib[n // 2 :]) / (n // 2))
    assert rms_so < rms_si * 0.45
    deess.process_inplace(0, out_sib)


def test_declicker_decrackle_and_declipper() -> None:
    sr = 48_000.0
    clean = [0.3 * math.sin(2.0 * math.pi * 300.0 * i / sr) for i in range(512)]
    clicked = list(clean)
    clicked[120] = 0.95
    clicked[121] = -0.92
    clicked[300] = 0.85

    dc_herm = DeClicker(DeClickerConfig(window_size=15, interpolation_mode="hermite"))
    assert dc_herm.config().interpolation_mode == "hermite"
    repaired_h = dc_herm.process(clicked)
    assert dc_herm.last_repaired_samples() >= 3
    assert abs(repaired_h[120] - clean[120]) < 0.15

    dc_ar = DeClicker(DeClickerConfig(window_size=15, interpolation_mode="ar"))
    repaired_ar = dc_ar.process(clicked)
    assert dc_ar.last_repaired_samples() >= 3
    assert abs(repaired_ar[120] - clean[120]) < 0.15

    crk = DeCrackle(DeCrackleConfig(threshold_sigma=4.0, max_crackle_len=3))
    out_crk = crk.process(clicked)
    assert crk.last_repaired_samples() >= 1
    assert len(out_crk) == 512

    # DeClipper (Hermite & Least-Squares)
    true_sig = [1.2 * math.sin(2.0 * math.pi * 220.0 * i / sr) for i in range(512)]
    clipped = [max(-0.9, min(0.9, x)) for x in true_sig]

    dclip_h = DeClipper(
        DeClipperConfig(threshold=0.89, max_clip_run=128, method="hermite")
    )
    out_dh = dclip_h.process(clipped)
    assert dclip_h.last_repaired_samples() > 0
    assert max(abs(x) for x in out_dh) > 0.91

    dclip_ls = DeClipper(
        DeClipperConfig(
            threshold=0.89, max_clip_run=128, gain_headroom_db=-1.0, method="ls"
        )
    )
    out_dl = dclip_ls.process(clipped)
    assert dclip_ls.last_repaired_samples() > 0
    assert len(out_dl) == 512


def test_spectral_denoiser_and_restoration_chain() -> None:
    sr = 48_000.0
    n = 8_192
    state = 0x1234_5678_9ABC_DEF0
    mask64 = 0xFFFF_FFFF_FFFF_FFFF
    noise: list[float] = []
    for _ in range(n):
        state = (state * 6364136223846793005 + 1) & mask64
        v = (float(state >> 33) / float(1 << 31) - 0.5) * 0.06
        noise.append(v)

    den = SpectralDenoiser(
        SpectralDenoiserConfig(
            sample_rate_hz=sr,
            fft_size=1_024,
            hop_size=256,
            reduction_db=24.0,
            sensitivity=1.5,
            freq_smoothing_bins=3,
            time_smoothing=0.7,
            oversubtraction=1.0,
        )
    )
    assert not den.has_noise_profile() and den.noise_profile() is None
    den.capture_noise_profile(noise)
    assert den.has_noise_profile() and den.noise_profile() is not None

    clean_tone = [0.5 * math.sin(2.0 * math.pi * 1_000.0 * i / sr) for i in range(n)]
    noisy = [noise[i] + clean_tone[i] for i in range(n)]
    out = den.process(noisy)
    mse_in = sum((noisy[i] - clean_tone[i]) ** 2 for i in range(1024, n - 1024))
    mse_out = sum((out[i] - clean_tone[i]) ** 2 for i in range(1024, n - 1024))
    assert mse_out < mse_in * 0.35

    # Silent edge guard (COLA_NORM_FLOOR)
    den.reset_temporal_state()
    edge = den.process([0.0] * 1_024 + noisy[:4_096])
    assert max(abs(x) for x in edge[:512]) < 1.0e-5

    # Short noise clip capture (< fft_size) & inplace processing
    den.capture_noise_profile(noise[:100])
    den_in = list(noisy[:1_024])
    den.process_inplace(den_in)
    assert den.process([]) == []

    # Composable RestorationChain with all 6 stages
    chain = RestorationChain(sr, 2)
    assert chain.sample_rate_hz() == sr and chain.channels() == 2
    chain.add_dc_remover(DcRemoverConfig())
    chain.add_de_hummer(DeHummerConfig(fundamental=HumFrequency.HZ_50))
    chain.add_de_clicker(DeClickerConfig())
    chain.add_de_clipper(DeClipperConfig())
    chain.add_de_esser(DeEsserConfig())
    chain.add_spectral_denoiser(den)
    assert chain.stage_count() == 6

    res = chain.process([[0.25] * 1_024, [-0.25] * 1_024])
    assert len(res) == 2 and len(res[0]) == 1_024
    chain.reset()

    # Additional branch coverage: small inputs, boundary clicks, negative clipping
    dc_small = DeClicker(DeClickerConfig(window_size=5))
    assert dc_small.process([]) == []
    assert dc_small.process([0.1, 0.2, 0.3]) == [0.1, 0.2, 0.3]
    edge_click = [0.95] + [0.0] * 20 + [0.95]
    repaired_edge = dc_small.process(edge_click)
    assert len(repaired_edge) == 22
    dc_small.process_inplace(repaired_edge)

    neg_clip = [0.0, -0.2, -0.95, -0.95, -0.95, -0.2, 0.0]
    dclip = DeClipper(DeClipperConfig(threshold=0.9, method="ls"))
    assert dclip.process([]) == []
    out_nc = dclip.process(neg_clip)
    assert len(out_nc) == 7
    dclip.process_inplace(out_nc)
    assert dclip.config().method == "ls"

    # Low-correlation stereo pair leaves polarity/lag untouched
    pr_uncorr = PhaseRepair(PhaseRepairConfig(min_correlation=0.99))
    pr_uncorr.process([0.1, -0.1] * 64, [0.1] * 128)
    assert pr_uncorr.last_detected_lag() == 0
    assert pr_uncorr.last_polarity_inverted() is False


def register_tests(suite: Suite) -> None:
    """Register all unit tests."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
