"""Property-based tests using deterministic SplitMix64 PRNG (``IND02``)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from indian_plucked_drone import (
    MAX_BLOCK_SAMPLES,
    SUBNORMAL_THRESHOLD,
    JawariBridge,
    JawariConfig,
    SantoorConfig,
    SantoorSynth,
    SarodConfig,
    SarodSynth,
    SitarConfig,
    SitarSynth,
    SplitMix64,
    TanpuraConfig,
    TanpuraSynth,
    TanpuraTuning,
    TarafBank,
    TarafConfig,
    VeenaConfig,
    VeenaSynth,
    VeenaVariant,
)


def _assert_hygienic(v: float) -> None:
    assert math.isfinite(v), f"non-finite sample {v}"
    assert -1.0 <= v <= 1.0, f"sample {v} outside [-1.0, 1.0]"
    assert v == 0.0 or abs(v) >= SUBNORMAL_THRESHOLD, f"subnormal sample {v:e}"
    assert not (v == 0.0 and math.copysign(1.0, v) < 0.0), "negative zero emitted"


def test_pbt_jawari_strictly_passive_and_energy_bounded() -> None:
    rng = SplitMix64(0x14D0_2001_0001)
    for _ in range(100):
        cfg = JawariConfig(
            curvature=rng.next_unit(),
            grazing_threshold=0.01 + rng.next_unit() * 0.99,
            jiva_thread=rng.next_unit(),
            brightness=rng.next_unit(),
            formant_sweep_depth=rng.next_unit(),
        )
        bridge = JawariBridge(cfg)
        in_energy = 0.0
        refl_energy = 0.0

        for step in range(256):
            x = rng.next_bipolar() * 0.9 if step < 64 else 0.0
            gain = bridge.effective_reflection_gain(x)
            assert 0.0 <= gain <= 1.0, f"non-passive jawari gain {gain}"
            refl, out = bridge.reflect(x)
            assert math.isfinite(refl) and math.isfinite(out)
            assert not (refl == 0.0 and math.copysign(1.0, refl) < 0.0)
            assert not (out == 0.0 and math.copysign(1.0, out) < 0.0)
            in_energy += x * x
            refl_energy += refl * refl

        assert refl_energy <= in_energy + 1e-10


def test_pbt_all_five_instruments_deterministic_bounded_and_hygienic() -> None:
    rng = SplitMix64(0x14D0_2002_5555)
    rates = (8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0)
    tunings = (
        TanpuraTuning.PA_SA_SA_SA,
        TanpuraTuning.MA_SA_SA_SA,
        TanpuraTuning.NI_SA_SA_SA,
        TanpuraTuning.FIVE_STRING_PA_SA_SA_SA,
    )

    for it in range(14):
        sr = rates[it % len(rates)]
        sa = 110.0 + rng.next_unit() * 180.0
        seed = rng.next_u64()
        block_len = 128 + (rng.next_u64() % (MAX_BLOCK_SAMPLES - 128))

        tuning = tunings[it % 4]
        base_tcfg = TanpuraConfig.new(sa, tuning)
        tcfg = TanpuraConfig(
            sa_hz=base_tcfg.sa_hz,
            tuning=base_tcfg.tuning,
            pluck_interval_seconds=base_tcfg.pluck_interval_seconds,
            pluck_velocity=base_tcfg.pluck_velocity,
            jawari=base_tcfg.jawari,
            body_resonance=base_tcfg.body_resonance,
            seed=seed,
        )
        t1 = TanpuraSynth(sr, tcfg)
        t2 = TanpuraSynth(sr, tcfg)
        b1 = [0.0] * block_len
        b2 = [0.0] * block_len
        t1.render_block(b1)
        t2.render_block(b2)
        assert b1 == b2
        for v in b1:
            _assert_hygienic(v)

        sitar = SitarSynth(sr, SitarConfig.yaman_11(sa))
        sitar.pluck_baj(
            sa * (1.0 + rng.next_unit() * 0.5),
            0.4 + rng.next_unit() * 0.6,
            0.12,
        )
        sitar.set_meend_cents(rng.next_unit() * 700.0)
        sitar.strum_chikari(0.6)
        sitar.render_block(b1)
        for v in b1:
            _assert_hygienic(v)

        sarod = SarodSynth(sr, SarodConfig.new(sa))
        sarod.pluck_baj(sa * 1.25, 0.8, 0.02)
        sarod.set_meend_cents(rng.next_bipolar() * 700.0)
        sarod.render_block(b1)
        for v in b1:
            _assert_hygienic(v)

        variant = VeenaVariant.RUDRA if it % 2 == 0 else VeenaVariant.SARASWATI
        veena = VeenaSynth(sr, VeenaConfig.new(variant, sa))
        veena.set_gamaka(rng.next_unit() * 12.0, rng.next_unit() * 300.0)
        veena.pluck_melody(sa, 0.85)
        veena.render_block(b1)
        for v in b1:
            _assert_hygienic(v)

        santoor = SantoorSynth(sr, SantoorConfig.standard_10_courses(sa))
        course_idx = rng.next_u64() % santoor.course_count()
        santoor.strike_course(course_idx, 0.85)
        santoor.render_block(b1)
        for v in b1:
            _assert_hygienic(v)


def test_pbt_taraf_sympathetic_resonance_selective_over_random_tonics() -> None:
    rng = SplitMix64(0x14D0_3003_7777)
    sr = 48_000.0
    for _ in range(12):
        sa = 180.0 + rng.next_unit() * 140.0
        off = sa * math.sqrt(2.0)
        cfg = TarafConfig(
            frequencies_hz=(sa, off),
            bridge_admittance=0.08,
            decay=0.9985,
            damping=0.10,
            output_gain=0.45,
        )
        bank = TarafBank(sr, cfg, rng.next_u64())
        samples = int(sr * 0.25)
        for n in range(samples):
            t = n / sr
            drive = 0.20 * math.sin(2.0 * math.pi * sa * t)
            out = bank.process_sample(drive)
            _assert_hygienic(out)
        e_sa = bank.delay_line_energy(0)
        e_off = bank.delay_line_energy(1)
        assert e_sa is not None and e_off is not None
        assert e_sa > e_off * 8.0


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "indian-plucked-drone/test_pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
