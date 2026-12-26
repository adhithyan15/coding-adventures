"""Property-based tests using inline SplitMix64 PRNG (zero external test deps)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from indian_wind_bowed_reed import (
    MAX_TARAF_STRINGS,
    MAX_VOICES,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    Bansuri,
    BansuriConfig,
    DroneStop,
    Harmonium,
    HarmoniumConfig,
    ReedBankMode,
    Sarangi,
    SarangiConfig,
    Shehnai,
    ShehnaiConfig,
    TarafStringConfig,
    TuningSystem,
)


class _PbtSplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG for property-based testing."""

    def __init__(self, seed: int) -> None:
        self.state = seed & U64_MAX

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return (z ^ (z >> 31)) & U64_MAX

    def bounded(self, n: int) -> int:
        threshold = (-n) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return (self.next_u64() >> 11) / float(1 << 53)


def assert_hygienic(buf: list[float]) -> None:
    """Verify every sample is finite, bounded in [-1, 1], and free of denormals/-0.0."""
    for s in buf:
        assert math.isfinite(s), f"non-finite sample {s}"
        assert -1.0 <= s <= 1.0, f"sample out of bounds: {s}"
        assert s == 0.0 or abs(s) >= SUBNORMAL_THRESHOLD, f"subnormal sample {s:e}"
        assert math.copysign(1.0, s) > 0.0 or s != 0.0, "negative zero emitted"


def test_pbt_splitmix64_golden_vectors() -> None:
    rng0 = _PbtSplitMix64(0)
    assert rng0.next_u64() == 16294208416658607535
    assert rng0.next_u64() == 7960286522194355700
    assert rng0.next_u64() == 487617019471545679


def test_pbt_bansuri_and_shehnai_deterministic_and_hygienic() -> None:
    rng = _PbtSplitMix64(0x13D0_0001_0002_0003)
    sample_rates = (8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0)

    for _ in range(40):
        sr = sample_rates[rng.bounded(len(sample_rates))]
        max_f = min(sr * 0.35, 2_000.0)
        freq = 110.0 + rng.unit() * (max_f - 110.0)

        b_cfg = BansuriConfig.default_for(sr)
        b_cfg.base_freq_hz = freq
        b_cfg.breath_pressure = 0.2 + rng.unit() * 1.1
        b_cfg.breath_noise_level = rng.unit() * 0.25
        b_cfg.bore_damping = rng.unit() * 0.9
        b_cfg.meend_glide_seconds = rng.unit() * 0.25
        b_cfg.gamaka_rate_hz = rng.unit() * 12.0
        b_cfg.gamaka_depth_cents = rng.unit() * 60.0
        b_cfg.seed = rng.next_u64()

        b1 = Bansuri(b_cfg)
        b2 = Bansuri(b_cfg)
        bansuri_bend = (rng.unit() - 0.5) * 800.0
        b1.set_meend_cents(bansuri_bend)
        b2.set_meend_cents(bansuri_bend)
        buf1 = [0.0] * 256
        buf2 = [0.0] * 256
        b1.render_block(buf1)
        b2.render_block(buf2)
        assert buf1 == buf2
        assert_hygienic(buf1)

        s_cfg = ShehnaiConfig.default_for(sr)
        s_cfg.base_freq_hz = freq
        s_cfg.breath_pressure = 0.3 + rng.unit() * 1.0
        s_cfg.reed_stiffness = 0.1 + rng.unit() * 0.8
        s_cfg.nasal_mix = rng.unit()
        s_cfg.seed = rng.next_u64()

        s1 = Shehnai(s_cfg)
        s2 = Shehnai(s_cfg)
        bend = (rng.unit() - 0.5) * 600.0
        s1.set_meend_cents(bend)
        s2.set_meend_cents(bend)
        s1.render_block(buf1)
        s2.render_block(buf2)
        assert buf1 == buf2
        assert_hygienic(buf1)


def test_pbt_harmonium_tunings_bellows_and_polyphony() -> None:
    rng = _PbtSplitMix64(0x13D0_4444_5555_6666)
    modes = (ReedBankMode.SINGLE, ReedBankMode.DUAL, ReedBankMode.TRIPLE)

    for _ in range(35):
        sr = 16_000.0 + rng.unit() * 80_000.0
        cfg = HarmoniumConfig.default_for(sr)
        cfg.tuning = (
            TuningSystem.SHRUTI_22
            if rng.bounded(2) == 0
            else TuningSystem.TWELVE_TET
        )
        cfg.reed_mode = modes[rng.bounded(3)]
        cfg.reed_detune_cents = rng.unit() * 15.0
        cfg.octave_coupler = rng.bounded(2) == 1

        h = Harmonium(cfg)
        h.set_pump_rate(rng.unit() * 2.5)
        h.pump_bellows(0.3 + rng.unit() * 0.9)

        max_deg = 22 if h.tuning() is TuningSystem.SHRUTI_22 else 12
        notes = 1 + rng.bounded(40)
        for _ in range(notes):
            deg = rng.bounded(max_deg)
            oct_off = rng.bounded(3) - 1
            vel = 0.1 + rng.unit() * 0.9
            h.note_on(deg, oct_off, vel)
            assert h.active_voice_count() <= MAX_VOICES

        h.set_drone_stop(
            0,
            DroneStop(
                enabled=rng.bounded(2) == 1,
                degree=0,
                octave_offset=-1,
                gain=rng.unit(),
            ),
        )

        block = [0.0] * 512
        h.render_block(block)
        assert_hygienic(block)
        assert 0.0 <= h.bellows_pressure() <= 1.5


def test_pbt_sarangi_sympathetic_taraf_and_passive_decay() -> None:
    rng = _PbtSplitMix64(0x13D0_7777_8888_9999)

    for _ in range(30):
        sr = 16_000.0 + rng.unit() * 80_000.0
        cfg = SarangiConfig.default_for(sr)
        n_taraf = rng.bounded(MAX_TARAF_STRINGS + 1)
        max_f = min(sr * 0.40, 4_000.0)
        cfg.taraf_strings = [
            TarafStringConfig(
                freq_hz=80.0 + rng.unit() * (max_f - 80.0),
                damping=0.02 + rng.unit() * 0.5,
                coupling=(rng.unit() * 2.0 - 1.0) * 0.95,
            )
            for _ in range(n_taraf)
        ]
        cfg.bow_force = 0.2 + rng.unit() * 1.4
        cfg.bow_velocity = (rng.unit() * 2.0 - 1.0) * 1.2
        cfg.bridge_coupling = rng.unit() * 0.95

        sarangi = Sarangi(cfg)
        assert sarangi.taraf_count() == n_taraf

        block = [0.0] * 256
        sarangi.render_block(block)
        assert_hygienic(block)

        sarangi.set_bow(0.0, 0.0)
        settle = [0.0] * 256
        sarangi.render_block(settle)
        early = [0.0] * 2048
        late = [0.0] * 2048
        sarangi.render_block(early)
        assert_hygienic(early)
        for _ in range(16):
            sarangi.render_block(late)
            assert_hygienic(late)
        e_early = sum(x * x for x in early)
        e_late = sum(x * x for x in late)
        assert e_late <= e_early + 1e-12, (
            f"passive sarangi energy grew after unbowing: {e_early} -> {e_late}"
        )


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "indian-wind-bowed-reed/test_pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
