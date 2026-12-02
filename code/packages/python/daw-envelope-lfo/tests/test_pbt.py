"""Property-based tests using inline SplitMix64 PRNG (`DAW01`)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_envelope_lfo import (
    MAX_MOD_NODES,
    MAX_MOD_ROUTES,
    MAX_STAGES,
    SUBNORMAL_THRESHOLD,
    CurveShape,
    DahdsrConfig,
    DahdsrEnvelope,
    EnvelopeLfoError,
    LfoConfig,
    LfoEngine,
    LfoPolarity,
    LfoRateHz,
    LfoRateTempoSync,
    LfoWaveform,
    LinearRampSmoother,
    ModRoute,
    ModulationMatrix,
    MsegConfig,
    MsegEnvelope,
    MsegPoint,
    OnePoleSmoother,
    TempoDivision,
    TriggerMode,
)

U64_MASK = 0xFFFF_FFFF_FFFF_FFFF


class SplitMix64:
    """Pure-Python deterministic 64-bit PRNG."""

    def __init__(self, seed: int) -> None:
        self.state = seed & U64_MASK

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MASK
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MASK
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MASK
        return (z ^ (z >> 31)) & U64_MASK

    def bounded(self, n: int) -> int:
        return self.next_u64() % n

    def unit(self) -> float:
        return (self.next_u64() >> 11) / float(1 << 53)

    def bipolar(self) -> float:
        return self.unit() * 2.0 - 1.0


def assert_hygienic(v: float, lo: float, hi: float) -> None:
    assert math.isfinite(v), f"non-finite sample {v}"
    assert lo <= v <= hi, f"sample {v} outside [{lo}, {hi}]"
    assert v == 0.0 or abs(v) >= SUBNORMAL_THRESHOLD, f"subnormal sample {v:e}"
    assert not (v == 0.0 and math.copysign(1.0, v) < 0.0), "negative zero emitted"


def test_pbt_dahdsr_invariants_across_curves_and_triggers() -> None:
    rng = SplitMix64(0xDA01_0001_0002_0003)
    curves = (CurveShape.LINEAR, CurveShape.EXPONENTIAL, CurveShape.LOGARITHMIC)
    modes = (TriggerMode.RETRIGGER, TriggerMode.LEGATO, TriggerMode.STEAL)

    for _ in range(80):
        sr = 100.0 + rng.unit() * 96_000.0
        cfg = DahdsrConfig(
            delay_seconds=rng.unit() * 0.01,
            attack_seconds=rng.unit() * 0.02,
            hold_seconds=rng.unit() * 0.01,
            decay_seconds=rng.unit() * 0.02,
            sustain_level=rng.unit(),
            release_seconds=rng.unit() * 0.02,
            attack_curve=curves[rng.bounded(3)],
            decay_curve=curves[rng.bounded(3)],
            release_curve=curves[rng.bounded(3)],
            trigger_mode=modes[rng.bounded(3)],
        )
        env = DahdsrEnvelope(sr, cfg)
        env.note_on()
        block = [0.0] * 128
        env.process_block(block)
        for s in block:
            assert_hygienic(s, 0.0, 1.0)
        env.note_on()
        env.process_block(block)
        for s in block:
            assert_hygienic(s, 0.0, 1.0)
        env.note_off()
        env.process_block(block)
        for s in block:
            assert_hygienic(s, 0.0, 1.0)


def test_pbt_mseg_monotonic_breakpoints_and_bounded_output() -> None:
    rng = SplitMix64(0xDA01_1111_2222_3333)
    curves = (CurveShape.LINEAR, CurveShape.EXPONENTIAL, CurveShape.LOGARITHMIC)

    for _ in range(60):
        count = 2 + rng.bounded(MAX_STAGES - 1)
        t = 0.0
        points: list[MsegPoint] = []
        for i in range(count):
            if i > 0:
                t += 0.001 + rng.unit() * 0.02
            points.append(
                MsegPoint(
                    time_seconds=t,
                    level=rng.unit(),
                    curve=curves[rng.bounded(3)],
                )
            )
        sustain_idx = (
            1 + rng.bounded(count - 2)
            if count >= 3 and rng.bounded(2) == 0
            else None
        )
        env = MsegEnvelope(
            1_000.0 + rng.unit() * 47_000.0,
            MsegConfig(points=points, sustain_index=sustain_idx, loop_range=None),
        )
        env.note_on()
        buf = [0.0] * 256
        env.process_block(buf)
        for s in buf:
            assert_hygienic(s, 0.0, 1.0)
        env.note_off()
        env.process_block(buf)
        for s in buf:
            assert_hygienic(s, 0.0, 1.0)


def test_pbt_lfo_determinism_and_range() -> None:
    rng = SplitMix64(0xDA01_4444_5555_6666)
    waveforms = (
        LfoWaveform.SINE,
        LfoWaveform.TRIANGLE,
        LfoWaveform.SAW_UP,
        LfoWaveform.SAW_DOWN,
        LfoWaveform.SQUARE,
        LfoWaveform.SAMPLE_AND_HOLD,
    )
    divisions = (
        TempoDivision.WHOLE,
        TempoDivision.HALF,
        TempoDivision.QUARTER,
        TempoDivision.EIGHTH,
        TempoDivision.SIXTEENTH,
        TempoDivision.DOTTED_QUARTER,
        TempoDivision.TRIPLET_EIGHTH,
    )

    for _ in range(60):
        sr = 1000.0 + rng.unit() * 95_000.0
        wf = waveforms[rng.bounded(len(waveforms))]
        pol = LfoPolarity.BIPOLAR if rng.bounded(2) == 0 else LfoPolarity.UNIPOLAR
        rate = (
            LfoRateHz(rng.unit() * 50.0)
            if rng.bounded(2) == 0
            else LfoRateTempoSync(
                bpm=40.0 + rng.unit() * 200.0,
                division=divisions[rng.bounded(len(divisions))],
            )
        )
        cfg = LfoConfig(
            waveform=wf,
            rate=rate,
            phase_offset=rng.unit(),
            polarity=pol,
            seed=rng.next_u64(),
        )
        lfo = LfoEngine(sr, cfg)
        a = [0.0] * 128
        lfo.process_block(a)
        lo, hi = (-1.0, 1.0) if pol is LfoPolarity.BIPOLAR else (0.0, 1.0)
        for s in a:
            assert_hygienic(s, lo, hi)
        lfo.reset_phase()
        b = [0.0] * 128
        lfo.process_block(b)
        assert a == b


def test_pbt_smoothers_never_overshoot_target() -> None:
    rng = SplitMix64(0xDA01_7777_8888_9999)
    for _ in range(60):
        sr = 100.0 + rng.unit() * 48_000.0
        time = rng.unit() * 0.05
        init = rng.bipolar() * 10.0
        target = rng.bipolar() * 10.0
        lo = min(init, target) - 1e-12
        hi = max(init, target) + 1e-12

        op = OnePoleSmoother(sr, time, init)
        op.set_target(target)
        for _ in range(128):
            assert_hygienic(op.next_sample(), lo, hi)

        lr = LinearRampSmoother(sr, time, init)
        lr.set_target(target)
        for _ in range(128):
            assert_hygienic(lr.next_sample(), lo, hi)


def test_pbt_modulation_matrix_dags_accept_and_reverse_reject() -> None:
    rng = SplitMix64(0xDA01_AAAA_BBBB_CCCC)
    for _ in range(40):
        n = 4 + rng.bounded(MAX_MOD_NODES - 4)
        mat = ModulationMatrix(n)
        route_count = 1 + rng.bounded(MAX_MOD_ROUTES // 2)
        for _ in range(route_count):
            a = rng.bounded(n - 1)
            b = a + 1 + rng.bounded(n - 1 - a)
            mat.add_route(
                ModRoute(
                    source=a,
                    target=b,
                    depth=rng.bipolar() * 2.0,
                    bipolar=rng.bounded(2) == 0,
                )
            )
        base = [rng.bipolar() for _ in range(n)]
        out = [0.0] * n
        mat.evaluate(base, out)
        for v in out:
            assert_hygienic(v, -1.0, 1.0)

        first = mat.routes()[0]
        with raises(EnvelopeLfoError) as exc:
            mat.add_route(
                ModRoute(
                    source=first.target,
                    target=first.source,
                    depth=0.5,
                    bipolar=True,
                )
            )
        assert exc.value.kind == "CycleDetected"

def register_tests(suite: Suite) -> None:
    """Register all pbt tests into ``suite``."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
