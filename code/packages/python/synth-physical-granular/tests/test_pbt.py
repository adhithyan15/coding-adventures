"""Property-based tests using inline SplitMix64 PRNG (zero external test deps)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from synth_physical_granular import (
    MAX_GRAINS,
    MAX_MODES,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    BidirectionalWaveguide,
    BidirectionalWaveguideConfig,
    FractionalDelayMode,
    GrainInterpolation,
    GrainWindow,
    GranularConfig,
    GranularSynth,
    KarplusStrongConfig,
    KarplusStrongString,
    ModalMode,
    ModalResonator,
    SynthError,
)


class _SplitMix64:
    def __init__(self, seed: int) -> None:
        self.state: int = seed & U64_MAX

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return z ^ (z >> 31)

    def bounded(self, n: int) -> int:
        threshold = ((-n) & U64_MAX) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return (self.next_u64() >> 11) / float(1 << 53)

    def bipolar(self) -> float:
        return self.unit() * 2.0 - 1.0


def assert_hygienic(v: float) -> None:
    assert math.isfinite(v), f"non-finite sample {v}"
    assert v == 0.0 or abs(v) >= SUBNORMAL_THRESHOLD, f"subnormal sample {v:e}"
    if v == 0.0:
        assert math.copysign(1.0, v) > 0.0, "negative zero emitted"


def test_pbt_karplus_strong_thiran_passive_energy_and_hygiene() -> None:
    rng = _SplitMix64(0x5E03_0001_0002_0003)
    for _ in range(40):
        sr = 8_000.0 + rng.unit() * 88_000.0
        freq = 50.0 + rng.unit() * (0.20 * sr)
        damping = min(max(rng.bipolar() * 0.998, -0.998), 0.998)
        brightness = rng.unit()
        pick_pos = rng.unit()

        ks = KarplusStrongString(
            sr,
            KarplusStrongConfig(
                frequency_hz=freq,
                damping_gain=damping,
                brightness=brightness,
                pick_position=pick_pos,
                fractional_mode=FractionalDelayMode.THIRAN_ALLPASS,
            ),
        )
        assert abs(ks.thiran_coeff) < 1.0
        assert abs(ks.bridge_gain) < 1.0
        ks.pluck(0.8, rng.next_u64())

        prev_e = ks.total_energy_sq()
        assert_hygienic(prev_e)
        for _ in range(24):
            out = [0.0]
            ks.process_block(None, out)
            assert_hygienic(out[0])
            next_e = ks.total_energy_sq()
            assert_hygienic(next_e)
            assert next_e <= prev_e + 1e-12
            prev_e = next_e


def test_pbt_bidirectional_waveguide_passive_energy_and_meend_glides() -> None:
    rng = _SplitMix64(0x5E03_1111_2222_3333)
    for _ in range(32):
        sr = 16_000.0 + rng.unit() * 80_000.0
        f0 = 80.0 + rng.unit() * 800.0
        f1 = 80.0 + rng.unit() * 800.0
        wg = BidirectionalWaveguide(
            sr,
            BidirectionalWaveguideConfig(
                frequency_hz=f0,
                bridge_damping_gain=0.9 + rng.unit() * 0.095,
                nut_reflection_gain=-(0.8 + rng.unit() * 0.2),
                brightness=rng.unit(),
                pick_position=rng.unit(),
                pickup_position=rng.unit(),
                fractional_mode=FractionalDelayMode.THIRAN_ALLPASS,
            ),
        )
        wg.pluck(0.9, rng.next_u64())

        prev_e = wg.total_energy_sq()
        for _ in range(16):
            out = [0.0]
            wg.process_block(None, out)
            assert_hygienic(out[0])
            next_e = wg.total_energy_sq()
            assert next_e <= prev_e + 1e-12
            prev_e = next_e

        wg_lag = BidirectionalWaveguide(
            sr,
            BidirectionalWaveguideConfig(
                frequency_hz=f0,
                fractional_mode=FractionalDelayMode.LAGRANGE_CUBIC,
            ),
        )
        wg_lag.pluck(0.75, rng.next_u64())
        frames = 64 + rng.bounded(128)
        curve = [f0 + (f1 - f0) * (float(i) / float(frames)) for i in range(frames)]
        out = [0.0] * frames
        wg_lag.process_block_with_freq(curve, None, out)
        for s in out:
            assert_hygienic(s)


def test_pbt_modal_resonator_strict_decay_and_pole_bounds() -> None:
    rng = _SplitMix64(0x5E03_4444_5555_6666)
    for _ in range(32):
        sr = 1.0 + rng.unit() * 191_999.0
        count = 1 + rng.bounded(MAX_MODES)
        min_hz = max(1.0e-6 * sr, 1.0e-4)
        max_hz = 0.49 * sr
        modes = [
            ModalMode(
                freq_hz=min_hz + rng.unit() * (max_hz - min_hz),
                decay_seconds=0.005 + rng.unit() * 5.0,
                amplitude=rng.bipolar() * 2.0,
            )
            for _ in range(count)
        ]

        modal = ModalResonator(sr, modes)
        for r in modal.pole_radii():
            assert r < 1.0
            assert r == 0.0 or r >= SUBNORMAL_THRESHOLD

        frames = 16 + rng.bounded(64)
        in_buf = [rng.bipolar() for _ in range(frames)]
        out = [0.0] * frames
        modal.process_block(in_buf, out)
        for s in out:
            assert_hygienic(s)

        prev_e = modal.total_energy_sq()
        assert_hygienic(prev_e)
        for _ in range(12):
            zout = [0.0]
            modal.process_block([0.0], zout)
            assert_hygienic(zout[0])
            next_e = modal.total_energy_sq()
            assert_hygienic(next_e)
            assert next_e <= prev_e + 1e-12
            prev_e = next_e


def test_pbt_granular_synth_determinism_bounded_grains_and_hygiene() -> None:
    rng = _SplitMix64(0x5E03_7777_8888_9999)
    for _ in range(24):
        sr = 8_000.0 + rng.unit() * 88_000.0
        src_len = 32 + rng.bounded(1024)
        source = [rng.bipolar() for _ in range(src_len)]
        win_kind = rng.bounded(3)
        if win_kind == 0:
            window: GrainWindow = GrainWindow.Hann()
        elif win_kind == 1:
            window = GrainWindow.Tukey(alpha=rng.unit())
        else:
            window = GrainWindow.Gaussian(sigma=0.05 + rng.unit() * 0.95)
        interp = (
            GrainInterpolation.LINEAR
            if rng.bounded(2) == 0
            else GrainInterpolation.CUBIC_HERMITE
        )
        max_grains = 1 + rng.bounded(MAX_GRAINS)
        cfg = GranularConfig(
            window=window,
            interpolation=interp,
            position=rng.unit(),
            grain_duration_ms=1.0 + rng.unit() * 80.0,
            density_hz=rng.unit() * 800.0,
            pitch_ratio=0.25 + rng.unit() * 3.75,
            position_spray=rng.unit(),
            pitch_spray_semitones=rng.unit() * 12.0,
            pan=rng.bipolar(),
            pan_spray=rng.unit(),
            gain=rng.unit() * 2.0,
            max_grains=max_grains,
            seed=rng.next_u64(),
        )

        g1 = GranularSynth(sr, source, cfg)
        g2 = GranularSynth(sr, source, cfg)
        frames = 32 + rng.bounded(256)
        l1 = [0.0] * frames
        r1 = [0.0] * frames
        l2 = [0.0] * frames
        r2 = [0.0] * frames

        g1.render_block(l1, r1)
        g2.render_block(l2, r2)
        assert l1 == l2
        assert r1 == r2
        assert g1.active_grain_count <= max_grains
        assert g1.active_grain_count <= MAX_GRAINS

        for sl, sr_sample in zip(l1, r1, strict=True):
            assert_hygienic(sl)
            assert_hygienic(sr_sample)


def test_pbt_transactional_rollback_equivalence() -> None:
    rng = _SplitMix64(0x5E03_AAAA_BBBB_CCCC)
    for _ in range(20):
        ks = KarplusStrongString(48_000.0, KarplusStrongConfig())
        ks.pluck(0.7, rng.next_u64())
        warm = 1 + rng.bounded(64)
        ks.process_block(None, [0.0] * warm)

        ks_expected = ks.clone()
        bad_idx = rng.bounded(8)
        bad_exc = [0.1] * 8
        bad_exc[bad_idx] = math.nan
        out = [123.456] * 8
        try:
            ks.process_block(bad_exc, out)
            raise AssertionError("expected SynthError")
        except SynthError as exc:
            assert exc.kind == "NonFiniteInput"
            assert exc.field == "excitation"
        assert all(x == 123.456 for x in out)

        a = [0.0] * 32
        b = [0.0] * 32
        ks.process_block(None, a)
        ks_expected.process_block(None, b)
        assert a == b


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "synth-physical-granular/test_pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
