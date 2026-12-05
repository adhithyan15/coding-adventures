"""Hostile input tests for ``daw_envelope_lfo`` (`DAW01`).

Covers CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-835, and CWE-1333.
"""

from __future__ import annotations

import ast
import math
import sys
from pathlib import Path

import pytest

from daw_envelope_lfo import (
    MAX_BLOCK_FRAMES,
    MAX_BPM,
    MAX_MOD_NODES,
    MAX_MOD_ROUTES,
    MAX_SAMPLE_RATE_HZ,
    MAX_STAGE_SECONDS,
    MAX_STAGES,
    U64_MAX,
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
    checked_sum_samples,
    flush_denormal,
    shape_unit,
    validate_finite,
)

NON_FINITES = (float("nan"), float("inf"), float("-inf"))


def test_cwe20_non_finite_and_huge_int_rejected() -> None:
    for bad in NON_FINITES:
        with pytest.raises(EnvelopeLfoError) as exc:
            flush_denormal(bad)
        assert exc.value.kind == "NonFiniteOutput"

        with pytest.raises(EnvelopeLfoError) as exc:
            DahdsrEnvelope(bad, DahdsrConfig())
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample_rate_hz"

        with pytest.raises(EnvelopeLfoError) as exc:
            DahdsrEnvelope(48_000.0, DahdsrConfig(sustain_level=bad))
        assert exc.value.field == "sustain_level"

        with pytest.raises(EnvelopeLfoError) as exc:
            DahdsrEnvelope(48_000.0, DahdsrConfig(attack_seconds=bad))
        assert exc.value.field == "attack_seconds"

        with pytest.raises(EnvelopeLfoError) as exc:
            LfoEngine(48_000.0, LfoConfig(rate=LfoRateHz(bad)))
        assert exc.value.field == "frequency_hz"

        with pytest.raises(EnvelopeLfoError) as exc:
            LfoEngine(48_000.0, LfoConfig(phase_offset=bad))
        assert exc.value.field == "phase_offset"

        with pytest.raises(EnvelopeLfoError) as exc:
            OnePoleSmoother(48_000.0, 0.01, bad)
        assert exc.value.field == "initial_value"

        with pytest.raises(EnvelopeLfoError) as exc:
            LinearRampSmoother(48_000.0, bad, 0.0)
        assert exc.value.field == "time_seconds"

    # Huge ints (10**500) and booleans must fail closed cleanly (never OverflowError)
    for bad_num in (True, False, 10**500, -(10**500), "48000"):  # type: ignore[arg-type]
        with pytest.raises(EnvelopeLfoError):
            DahdsrEnvelope(bad_num, DahdsrConfig())  # type: ignore[arg-type]
        with pytest.raises(EnvelopeLfoError):
            flush_denormal(bad_num)  # type: ignore[arg-type]

    assert shape_unit(float("nan"), CurveShape.LINEAR) == 0.0
    assert shape_unit(10**500, CurveShape.LINEAR) == 0.0
    assert shape_unit(True, CurveShape.LINEAR) == 0.0  # type: ignore[arg-type]
    assert shape_unit(0.5, "invalid") == 0.0  # type: ignore[arg-type]


def test_cwe20_type_and_config_validation() -> None:
    with pytest.raises(EnvelopeLfoError):
        DahdsrEnvelope(48_000.0, "bad")  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        DahdsrEnvelope(48_000.0, DahdsrConfig(attack_curve="bad"))  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        DahdsrEnvelope(48_000.0, DahdsrConfig(trigger_mode="bad"))  # type: ignore[arg-type]

    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(48_000.0, "bad")  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(48_000.0, MsegConfig(points=[MsegPoint(0.0, 0.0)]))
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(48_000.0, MsegConfig(points=["bad", "bad"]))  # type: ignore[list-item]
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[MsegPoint(0.0, 0.0, "bad"), MsegPoint(0.1, 1.0)]  # type: ignore[arg-type]
            ),
        )
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(points=[MsegPoint(-0.1, 0.0), MsegPoint(0.1, 1.0)]),
        )
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[MsegPoint(0.0, 0.0), MsegPoint(0.1, 1.0)],
                loop_range=(0,),  # type: ignore[arg-type]
            ),
        )
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[MsegPoint(0.0, 0.0), MsegPoint(0.1, 1.0)],
                loop_range=(True, 1),  # type: ignore[arg-type]
            ),
        )
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[MsegPoint(0.0, 0.0), MsegPoint(0.1, 1.0)],
                loop_range=(0, 2),
            ),
        )
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[
                    MsegPoint(0.0, 0.0),
                    MsegPoint(0.1, 1.0),
                    MsegPoint(0.2, 0.5),
                ],
                sustain_index=1,
                loop_range=(0, 2),
            ),
        )

    with pytest.raises(EnvelopeLfoError):
        LfoEngine(48_000.0, "bad")  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        LfoEngine(48_000.0, LfoConfig(waveform="bad"))  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        LfoEngine(48_000.0, LfoConfig(polarity="bad"))  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        LfoEngine(48_000.0, LfoConfig(rate="bad"))  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        LfoEngine(
            48_000.0,
            LfoConfig(rate=LfoRateTempoSync(bpm=120.0, division="bad")),  # type: ignore[arg-type]
        )
    with pytest.raises(EnvelopeLfoError):
        LfoEngine(
            2.0,
            LfoConfig(
                rate=LfoRateTempoSync(bpm=600.0, division=TempoDivision.THIRTY_SECOND)
            ),
        )

    with pytest.raises(EnvelopeLfoError):
        ModulationMatrix(0)
    with pytest.raises(EnvelopeLfoError):
        ModulationMatrix(True)  # type: ignore[arg-type]
    mat = ModulationMatrix(2)
    with pytest.raises(EnvelopeLfoError):
        mat.add_route("bad")  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        mat.add_route(ModRoute(source=2, target=0, depth=0.5))
    with pytest.raises(EnvelopeLfoError):
        mat.add_route(ModRoute(source=0, target=2, depth=0.5))
    with pytest.raises(EnvelopeLfoError):
        mat.add_route(ModRoute(source=0, target=1, depth=0.5, bipolar="bad"))  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        mat.evaluate([0.0], [0.0, 0.0])
    with pytest.raises(EnvelopeLfoError):
        mat.evaluate([0.0, 0.0], [0.0])

    # LinearRampSmoother 1-sample extreme ramp and block validation
    fmax = sys.float_info.max
    lr_one = LinearRampSmoother(1.0, 1.0, -fmax)
    lr_one.set_target(fmax)
    assert lr_one.next_sample() == fmax

    op = OnePoleSmoother(48_000.0, 0.01, -fmax)
    op.set_target(fmax)
    op_buf = [0.0] * 4
    op.process_block(op_buf)
    assert all(math.isfinite(x) for x in op_buf)

    with pytest.raises(EnvelopeLfoError):
        op.process_block([0.0] * (MAX_BLOCK_FRAMES + 1))

    # Zero-duration MSEG segments and trailing sustain
    mseg_zero = MsegEnvelope(
        10.0,
        MsegConfig(
            points=[
                MsegPoint(0.0, 0.0),
                MsegPoint(0.0, 0.5),
                MsegPoint(0.2, 1.0),
                MsegPoint(0.2, 0.0),
            ],
            sustain_index=None,
            loop_range=None,
        ),
    )
    mseg_zero.note_on()
    out_mseg = [0.0] * 4
    mseg_zero.process_block(out_mseg)
    assert not mseg_zero.is_active()
    assert mseg_zero.next_sample() == 0.0

    with pytest.raises(EnvelopeLfoError):
        mseg_zero.process_block([0.0] * (MAX_BLOCK_FRAMES + 1))


def test_cwe20_out_of_range_and_non_monotonic_rejected() -> None:
    for bad_sustain in (-0.01, -1.0, 1.0001, 100.0):
        with pytest.raises(EnvelopeLfoError) as exc:
            DahdsrEnvelope(48_000.0, DahdsrConfig(sustain_level=bad_sustain))
        assert exc.value.kind == "OutOfRange"
        assert exc.value.field == "sustain_level"

    with pytest.raises(EnvelopeLfoError) as exc:
        DahdsrEnvelope(48_000.0, DahdsrConfig(release_seconds=-0.001))
    assert exc.value.field == "release_seconds"

    with pytest.raises(EnvelopeLfoError) as exc:
        LfoEngine(48_000.0, LfoConfig(rate=LfoRateHz(-1.0)))
    assert exc.value.field == "frequency_hz"

    with pytest.raises(EnvelopeLfoError) as exc:
        LfoEngine(48_000.0, LfoConfig(rate=LfoRateHz(24_001.0)))
    assert exc.value.field == "frequency_hz"

    with pytest.raises(EnvelopeLfoError) as exc:
        LfoEngine(
            48_000.0,
            LfoConfig(
                rate=LfoRateTempoSync(bpm=MAX_BPM + 1.0, division=TempoDivision.QUARTER)
            ),
        )
    assert exc.value.field == "bpm"

    with pytest.raises(EnvelopeLfoError) as exc:
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[
                    MsegPoint(0.0, 0.0),
                    MsegPoint(0.5, 1.0),
                    MsegPoint(0.25, 0.0),
                ]
            ),
        )
    assert exc.value.kind == "NonMonotonicTime"
    assert exc.value.index == 2

    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(points=[MsegPoint(0.1, 0.0), MsegPoint(0.2, 1.0)]),
        )

    mat = ModulationMatrix(2)
    for bad in NON_FINITES:
        with pytest.raises(EnvelopeLfoError) as exc:
            mat.add_route(ModRoute(source=0, target=1, depth=bad, bipolar=True))
        assert exc.value.field == "depth"

        out = [0.25, -0.75]
        with pytest.raises(EnvelopeLfoError) as exc:
            mat.evaluate([0.5, bad], out)
        assert exc.value.field == "base_values"
        assert out == [0.25, -0.75]


def test_cwe20_extreme_opposite_sign_smoothers() -> None:
    fmax = sys.float_info.max
    op = OnePoleSmoother(48_000.0, 0.01, -fmax)
    op.set_target(fmax)
    s1 = op.next_sample()
    assert math.isfinite(s1)
    assert s1 < 0.0

    lr = LinearRampSmoother(10.0, 0.4, -fmax)
    lr.set_target(fmax)
    assert not lr.is_settled()
    l1 = lr.next_sample()
    l2 = lr.next_sample()
    l3 = lr.next_sample()
    l4 = lr.next_sample()
    assert math.isfinite(l1) and -fmax < l1 < 0.0
    assert math.isfinite(l2) and abs(l2) <= fmax * 1e-12
    assert math.isfinite(l3) and 0.0 < l3 < fmax
    assert l4 == fmax
    assert lr.is_settled()


def test_cwe20_subnormals_and_negative_zero_flushed() -> None:
    for tiny in (-0.0, 1.0e-310, -1.0e-310, 1.0e-40, -1.0e-40):
        flushed = flush_denormal(tiny)
        assert flushed == 0.0
        assert math.copysign(1.0, flushed) == 1.0

    smoother = OnePoleSmoother(48_000.0, 0.001, 1.0e-25)
    smoother.set_target(0.0)
    for _ in range(500):
        v = smoother.next_sample()
        assert v == 0.0 or abs(v) >= 1.0e-30
        assert not (v == 0.0 and math.copysign(1.0, v) < 0.0)


def test_cwe190_369_zero_divisors_and_integer_bounds() -> None:
    with pytest.raises(EnvelopeLfoError) as exc:
        DahdsrEnvelope(0.0, DahdsrConfig())
    assert exc.value.kind == "ZeroDivision"

    with pytest.raises(EnvelopeLfoError) as exc:
        MsegEnvelope(
            0.0, MsegConfig(points=[MsegPoint(0.0, 0.0), MsegPoint(0.1, 1.0)])
        )
    assert exc.value.kind == "ZeroDivision"

    with pytest.raises(EnvelopeLfoError) as exc:
        LfoEngine(
            48_000.0,
            LfoConfig(rate=LfoRateTempoSync(bpm=0.0, division=TempoDivision.QUARTER)),
        )
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "bpm"

    with pytest.raises(EnvelopeLfoError):
        OnePoleSmoother(1.0e-310, 0.1, 0.0)

    with pytest.raises(EnvelopeLfoError):
        DahdsrEnvelope(
            MAX_SAMPLE_RATE_HZ, DahdsrConfig(attack_seconds=MAX_STAGE_SECONDS + 1.0)
        )

    # Checked u64 sum overflow
    with pytest.raises(EnvelopeLfoError):
        checked_sum_samples([U64_MAX, 1])

    # Explicit u64/u16 bounds on seed and ModRoute
    with pytest.raises(EnvelopeLfoError):
        LfoEngine(48_000.0, LfoConfig(seed=U64_MAX + 1))
    with pytest.raises(EnvelopeLfoError):
        LfoEngine(48_000.0, LfoConfig(seed=-1))
    mat = ModulationMatrix(4)
    with pytest.raises(EnvelopeLfoError):
        mat.add_route(ModRoute(source=0, target=0x1_0000, depth=0.5))

    lr = LinearRampSmoother(48_000.0, 0.0, 0.0)
    lr.set_target(0.75)
    assert lr.next_sample() == 0.75


def test_cwe400_resource_limits_enforced() -> None:
    with pytest.raises(EnvelopeLfoError):
        DahdsrEnvelope(MAX_SAMPLE_RATE_HZ + 1.0, DahdsrConfig())

    too_many = [MsegPoint(i * 0.01, 0.5) for i in range(MAX_STAGES + 1)]
    with pytest.raises(EnvelopeLfoError) as exc:
        MsegEnvelope(48_000.0, MsegConfig(points=too_many))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_STAGES"

    with pytest.raises(EnvelopeLfoError) as exc:
        ModulationMatrix(MAX_MOD_NODES + 1)
    assert exc.value.limit == "MAX_MOD_NODES"

    mat = ModulationMatrix(MAX_MOD_NODES)
    for i in range(MAX_MOD_ROUTES):
        src = i // 2
        dst = min(src + 1 + (i % 2), MAX_MOD_NODES - 1)
        mat.add_route(ModRoute(source=src, target=dst, depth=0.25, bipolar=True))
    with pytest.raises(EnvelopeLfoError) as exc:
        mat.add_route(ModRoute(source=0, target=100, depth=0.1, bipolar=True))
    assert exc.value.limit == "MAX_MOD_ROUTES"

    big_block = [0.0] * (MAX_BLOCK_FRAMES + 1)
    env = DahdsrEnvelope(48_000.0, DahdsrConfig())
    with pytest.raises(EnvelopeLfoError) as exc:
        env.process_block(big_block)
    assert exc.value.limit == "MAX_BLOCK_FRAMES"

    lfo = LfoEngine(
        48_000.0,
        LfoConfig(
            waveform=LfoWaveform.SINE,
            rate=LfoRateHz(1.0),
            polarity=LfoPolarity.BIPOLAR,
        ),
    )
    with pytest.raises(EnvelopeLfoError) as exc:
        lfo.process_block(big_block)
    assert exc.value.limit == "MAX_BLOCK_FRAMES"


def test_cwe674_835_cycles_and_zero_length_loops_rejected() -> None:
    mat = ModulationMatrix(8)
    with pytest.raises(EnvelopeLfoError) as exc:
        mat.add_route(ModRoute(source=2, target=2, depth=0.5, bipolar=True))
    assert exc.value.kind == "CycleDetected"
    assert exc.value.source == 2
    assert exc.value.target == 2

    mat.add_route(ModRoute(source=0, target=1, depth=0.5, bipolar=True))
    mat.add_route(ModRoute(source=1, target=2, depth=0.5, bipolar=True))
    mat.add_route(ModRoute(source=2, target=3, depth=0.5, bipolar=True))

    with pytest.raises(EnvelopeLfoError) as exc:
        mat.add_route(ModRoute(source=3, target=0, depth=0.5, bipolar=True))
    assert exc.value.kind == "CycleDetected"
    assert exc.value.source == 3
    assert exc.value.target == 0
    assert len(mat.routes()) == 3

    with pytest.raises(EnvelopeLfoError) as exc:
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[
                    MsegPoint(0.0, 0.0),
                    MsegPoint(0.1, 1.0),
                    MsegPoint(0.1, 0.5),
                    MsegPoint(0.5, 0.0),
                ],
                loop_range=(1, 2),
            ),
        )
    assert exc.value.kind == "InvalidLoopOrSustain"


def test_cwe1333_and_cwe674_static_invariants() -> None:
    pkg_src = Path(__file__).resolve().parents[1] / "src" / "daw_envelope_lfo"
    for py_file in pkg_src.rglob("*.py"):
        tree = ast.parse(py_file.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    assert alias.name != "re"
            elif isinstance(node, ast.ImportFrom):
                assert node.module != "re"


def test_cwe20_hostile_containers_atomic_and_ftz_canonicalization() -> None:
    env = DahdsrEnvelope(48_000.0, DahdsrConfig(delay_seconds=0.0, attack_seconds=0.01))
    env.note_on()
    for bad_out in ((0.0, 0.0), None, "ab", b"ab", bytearray(b"ab")):
        with pytest.raises(EnvelopeLfoError):
            env.process_block(bad_out)  # type: ignore[arg-type]
        assert env.level() == 0.0

    mseg = MsegEnvelope(
        48_000.0, MsegConfig(points=[MsegPoint(0.0, 0.0), MsegPoint(0.1, 1.0)])
    )
    mseg.note_on()
    with pytest.raises(EnvelopeLfoError):
        mseg.process_block((0.0, 0.0))  # type: ignore[arg-type]
    assert mseg.level() == 0.0

    lfo = LfoEngine(
        48_000.0,
        LfoConfig(waveform=LfoWaveform.SINE, rate=LfoRateHz(-0.0)),
    )
    assert isinstance(lfo._config.rate, LfoRateHz)
    assert math.copysign(1.0, lfo._config.rate.hz) > 0.0
    lfo_sub = LfoEngine(48_000.0, LfoConfig(rate=LfoRateHz(5e-324)))
    assert isinstance(lfo_sub._config.rate, LfoRateHz)
    assert lfo_sub._config.rate.hz == 0.0
    assert math.copysign(1.0, lfo_sub._config.rate.hz) > 0.0
    lfo_sub.set_rate(LfoRateHz(-0.0))
    assert lfo_sub._config.rate.hz == 0.0
    assert math.copysign(1.0, lfo_sub._config.rate.hz) > 0.0

    with pytest.raises(EnvelopeLfoError):
        lfo.process_block((0.0, 0.0))  # type: ignore[arg-type]
    assert lfo.phase() == 0.0

    op = OnePoleSmoother(48_000.0, 0.01, 0.0)
    op.set_target(1.0)
    with pytest.raises(EnvelopeLfoError):
        op.process_block((0.0, 0.0))  # type: ignore[arg-type]
    assert op.current() == 0.0

    lr = LinearRampSmoother(48_000.0, 0.01, 0.0)
    lr.set_target(1.0)
    with pytest.raises(EnvelopeLfoError):
        lr.process_block((0.0, 0.0))  # type: ignore[arg-type]
    assert lr.current() == 0.0

    mat = ModulationMatrix(2)
    for bad_seq in (None, "ab", b"ab", bytearray(b"ab")):
        with pytest.raises(EnvelopeLfoError):
            mat.evaluate(bad_seq, [0.0, 0.0])  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        mat.evaluate([0.0, 0.0], (0.0, 0.0))  # type: ignore[arg-type]

    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(48_000.0, MsegConfig(points=None))  # type: ignore[arg-type]
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[MsegPoint(0.0, 0.0), MsegPoint(0.1, 1.0)],
                loop_range=123,  # type: ignore[arg-type]
            ),
        )

    for tiny in (-0.0, 5e-324, -5e-324, 1.0e-35):
        vf = validate_finite("x", tiny)
        assert vf == 0.0 and math.copysign(1.0, vf) > 0.0

    # Round 2 surgical fixes: checked_sum_samples(None) & negative subnormals rejected
    for bad_counts in (None, "abc", b"abc", bytearray(b"abc")):
        with pytest.raises(EnvelopeLfoError):
            checked_sum_samples(bad_counts)  # type: ignore[arg-type]

    with pytest.raises(EnvelopeLfoError):
        LfoEngine(48_000.0, LfoConfig(rate=LfoRateHz(-5e-324)))
    with pytest.raises(EnvelopeLfoError):
        MsegEnvelope(
            48_000.0,
            MsegConfig(points=[MsegPoint(0.0, 0.0), MsegPoint(-5e-324, 1.0)]),
        )
    with pytest.raises(EnvelopeLfoError) as exc:
        MsegEnvelope(
            48_000.0,
            MsegConfig(
                points=[
                    MsegPoint(0.0, 0.0),
                    MsegPoint(2e-31, 0.5),
                    MsegPoint(1e-31, 1.0),
                ]
            ),
        )
    assert exc.value.kind == "NonMonotonicTime"
