"""Hostile input tests for ``indian_plucked_drone`` (``IND02``).

Covers CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-1333, defensive
copying of mutable sequences, boolean/huge-int rejection, FTZ before/after
range checks, and transactional ``render_block`` guarantees.
"""

from __future__ import annotations

import ast
import collections
import math
from pathlib import Path

import pytest

from indian_plucked_drone import (
    MAX_BLOCK_SAMPLES,
    MAX_MODES,
    MAX_SAMPLE_RATE_HZ,
    MAX_STRING_FREQ_HZ,
    MAX_STRINGS,
    MAX_TARAF_STRINGS,
    MIN_SAMPLE_RATE_HZ,
    MIN_STRING_FREQ_HZ,
    U64_MAX,
    IndianInstrumentError,
    JawariBridge,
    JawariConfig,
    ModalBodyResonator,
    ModalSpec,
    PluckedString,
    SantoorConfig,
    SantoorCourse,
    SantoorSynth,
    SarodConfig,
    SarodSynth,
    SitarConfig,
    SitarSynth,
    SplitMix64,
    StringParams,
    TanpuraConfig,
    TanpuraSynth,
    TanpuraTuning,
    TarafBank,
    TarafConfig,
    VeenaConfig,
    VeenaSynth,
    VeenaVariant,
    flush_denormal,
    validate_finite,
    validate_int_range,
    validate_positive_bounded,
    validate_range,
)

NON_FINITES = (float("nan"), float("inf"), float("-inf"))


def test_hostile_cwe_20_non_finite_inputs_rejected() -> None:
    for bad in NON_FINITES:
        with pytest.raises(IndianInstrumentError) as exc:
            flush_denormal(bad)
        assert exc.value.kind == "NonFiniteOutput"

        with pytest.raises(IndianInstrumentError) as exc:
            PluckedString(bad, StringParams.melody(220.0), 1)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample_rate_hz"

        with pytest.raises(IndianInstrumentError) as exc:
            PluckedString(48_000.0, StringParams.melody(bad), 1)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "freq_hz"

        with pytest.raises(IndianInstrumentError) as exc:
            JawariBridge(JawariConfig(curvature=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "curvature"

        with pytest.raises(IndianInstrumentError) as exc:
            JawariBridge(JawariConfig(grazing_threshold=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "grazing_threshold"

        yaman = TarafConfig.sitar_yaman_11(261.63)
        with pytest.raises(IndianInstrumentError) as exc:
            TarafBank(
                48_000.0,
                TarafConfig(
                    frequencies_hz=yaman.frequencies_hz,
                    bridge_admittance=bad,
                ),
                1,
            )
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "bridge_admittance"

        with pytest.raises(IndianInstrumentError) as exc:
            TanpuraSynth(48_000.0, TanpuraConfig(pluck_interval_seconds=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "pluck_interval_seconds"

        vcfg = VeenaConfig.new(VeenaVariant.RUDRA, 130.81)
        with pytest.raises(IndianInstrumentError) as exc:
            VeenaSynth(
                48_000.0,
                VeenaConfig(
                    variant=vcfg.variant,
                    sa_hz=vcfg.sa_hz,
                    melody_freq_hz=vcfg.melody_freq_hz,
                    tala_freqs_hz=vcfg.tala_freqs_hz,
                    jawari=vcfg.jawari,
                    gamaka_rate_hz=bad,
                ),
            )
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "gamaka_rate_hz"


def test_hostile_cwe_20_booleans_and_huge_ints_rejected() -> None:
    for bad_num in (True, False, 10**500, -(10**500), (1 << 1020) + 1, "48000"):
        with pytest.raises(IndianInstrumentError):
            PluckedString(bad_num, StringParams.melody(220.0), 1)  # type: ignore[arg-type]
        with pytest.raises(IndianInstrumentError):
            flush_denormal(bad_num)  # type: ignore[arg-type]
        with pytest.raises(IndianInstrumentError):
            validate_finite("x", bad_num)  # type: ignore[arg-type]

    for bad_seed in (True, False, -1, U64_MAX + 1, "123"):
        with pytest.raises(IndianInstrumentError):
            SplitMix64(bad_seed)  # type: ignore[arg-type]
        with pytest.raises(IndianInstrumentError):
            PluckedString(48_000.0, StringParams.melody(220.0), bad_seed)  # type: ignore[arg-type]

    for bad_int in (True, False, -1, 100):
        with pytest.raises(IndianInstrumentError):
            validate_int_range("idx", bad_int, 0, 10)  # type: ignore[arg-type]

    tanpura = TanpuraSynth(48_000.0, TanpuraConfig.default())
    with pytest.raises(IndianInstrumentError):
        tanpura.set_auto_cycle(1)  # type: ignore[arg-type]


def test_hostile_cwe_369_zero_divisors_and_empty_inputs_rejected() -> None:
    with pytest.raises(IndianInstrumentError) as exc:
        PluckedString(0.0, StringParams.melody(220.0), 1)
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(IndianInstrumentError) as exc:
        PluckedString(48_000.0, StringParams.melody(0.0), 1)
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "freq_hz"

    with pytest.raises(IndianInstrumentError) as exc:
        JawariBridge(JawariConfig(grazing_threshold=0.0))
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "grazing_threshold"

    with pytest.raises(IndianInstrumentError) as exc:
        TanpuraSynth(
            48_000.0,
            TanpuraConfig.new(130.81, TanpuraTuning.custom(())),
        )
    assert exc.value.kind == "EmptyInput"
    assert exc.value.field == "tanpura_strings"

    with pytest.raises(IndianInstrumentError) as exc:
        SantoorSynth(48_000.0, SantoorConfig(courses=()))
    assert exc.value.kind == "EmptyInput"
    assert exc.value.field == "courses"


def test_hostile_cwe_20_range_bounds_enforced() -> None:
    with pytest.raises(IndianInstrumentError) as exc:
        PluckedString(MIN_SAMPLE_RATE_HZ - 1.0, StringParams.melody(220.0), 1)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(IndianInstrumentError) as exc:
        PluckedString(MAX_SAMPLE_RATE_HZ + 1.0, StringParams.melody(220.0), 1)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "sample_rate_hz"

    for bad_k in (-1.5, -1.0, 1.0, 1.0001, 5.0):
        with pytest.raises(IndianInstrumentError) as exc:
            TarafBank(
                48_000.0,
                TarafConfig(frequencies_hz=(261.63,), bridge_admittance=bad_k),
                1,
            )
        assert exc.value.kind == "OutOfRange"
        assert exc.value.field == "bridge_admittance"

    sitar = SitarSynth(48_000.0, SitarConfig.yaman_11(261.63))
    with pytest.raises(IndianInstrumentError) as exc:
        sitar.set_meend_cents(-0.01)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "meend_cents"

    with pytest.raises(IndianInstrumentError) as exc:
        sitar.set_meend_cents(700.01)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "meend_cents"

    for bad_idx in (99, -1, True):
        with pytest.raises(IndianInstrumentError) as exc:
            sitar.pluck_chikari(bad_idx, 0.5)  # type: ignore[arg-type]
        assert exc.value.kind == "OutOfRange"
        assert exc.value.field == "chikari_index"

        with pytest.raises(IndianInstrumentError) as exc:
            sitar.taraf_mut().pluck_string(bad_idx, 0.5)  # type: ignore[arg-type]
        assert exc.value.kind == "OutOfRange"
        assert exc.value.field == "taraf_index"

    santoor = SantoorSynth(48_000.0, SantoorConfig.standard_10_courses(261.63))
    for bad_idx in (99, -1, True):
        with pytest.raises(IndianInstrumentError) as exc:
            santoor.strike_course(bad_idx, 0.8)  # type: ignore[arg-type]
        assert exc.value.kind == "OutOfRange"
        assert exc.value.field == "course_index"

    for bad_cnt in (0, 5, True):
        with pytest.raises(IndianInstrumentError):
            SantoorSynth(
                48_000.0,
                SantoorConfig(
                    courses=(
                        SantoorCourse(
                            freq_hz=261.63,
                            strings_in_course=bad_cnt,  # type: ignore[arg-type]
                            detune_cents=2.0,
                        ),
                    )
                ),
            )


def test_hostile_cwe_400_resource_limits_enforced() -> None:
    with pytest.raises(IndianInstrumentError) as exc:
        TarafBank(
            48_000.0,
            TarafConfig(frequencies_hz=[220.0] * (MAX_TARAF_STRINGS + 1)),
            1,
        )
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_TARAF_STRINGS"
    assert exc.value.actual == 17
    assert exc.value.max == 16

    with pytest.raises(IndianInstrumentError) as exc:
        TanpuraSynth(
            48_000.0,
            TanpuraConfig.new(
                130.81, TanpuraTuning.custom([220.0] * (MAX_STRINGS + 1))
            ),
        )
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_STRINGS"
    assert exc.value.actual == 33
    assert exc.value.max == 32

    with pytest.raises(IndianInstrumentError) as exc:
        SantoorSynth(
            48_000.0,
            SantoorConfig(
                courses=[
                    SantoorCourse(
                        freq_hz=261.63,
                        strings_in_course=3,
                        detune_cents=2.0,
                    )
                ]
                * 11
            ),
        )
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_STRINGS"

    with pytest.raises(IndianInstrumentError) as exc:
        ModalBodyResonator(
            48_000.0,
            [ModalSpec(freq_hz=200.0, decay_radius=0.98, gain=0.3)]
            * (MAX_MODES + 1),
            0.5,
            0.5,
        )
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_MODES"

    huge = [0.0] * (MAX_BLOCK_SAMPLES + 1)
    instruments = (
        TanpuraSynth(48_000.0, TanpuraConfig.default()),
        SitarSynth(48_000.0, SitarConfig.yaman_11(261.63)),
        SarodSynth(48_000.0, SarodConfig.new(196.0)),
        VeenaSynth(48_000.0, VeenaConfig.new(VeenaVariant.SARASWATI, 174.61)),
        SantoorSynth(48_000.0, SantoorConfig.standard_10_courses(261.63)),
    )
    for inst in instruments:
        with pytest.raises(IndianInstrumentError) as exc:
            inst.render_block(huge)
        assert exc.value.kind == "LimitExceeded"
        assert exc.value.limit == "MAX_BLOCK_SAMPLES"


def test_transactional_render_block_never_mutates_on_error() -> None:
    sitar_a = SitarSynth(48_000.0, SitarConfig.yaman_11(261.63))
    sitar_a.pluck_baj(261.63, 0.9, 0.14)
    sitar_b = sitar_a.clone()

    huge = [7.0] * (MAX_BLOCK_SAMPLES + 1)
    with pytest.raises(IndianInstrumentError):
        sitar_a.render_block(huge)
    assert all(v == 7.0 for v in huge)

    poisoned = [150.0] * 128
    poisoned[99] = float("nan")
    out_err = [5.0] * 128
    with pytest.raises(IndianInstrumentError):
        sitar_a.render_block_with_meend(poisoned, out_err)
    assert all(v == 5.0 for v in out_err)

    short_curve = [100.0] * 64
    with pytest.raises(IndianInstrumentError):
        sitar_a.render_block_with_meend(short_curve, out_err)
    assert all(v == 5.0 for v in out_err)

    for bad_out in (
        collections.deque([0.0] * 16),
        (0.0, 0.0),
        None,
        "ab",
        b"ab",
        bytearray(b"ab"),
    ):
        with pytest.raises(IndianInstrumentError):
            sitar_a.render_block(bad_out)  # type: ignore[arg-type]
        with pytest.raises(IndianInstrumentError):
            sitar_a.render_block_with_meend([0.0] * 2, bad_out)  # type: ignore[arg-type]

    block_a = [0.0] * 512
    block_b = [0.0] * 512
    sitar_a.render_block(block_a)
    sitar_b.render_block(block_b)
    assert block_a == block_b


def test_hostile_non_list_output_and_defensive_copies() -> None:
    tanpura = TanpuraSynth(48_000.0, TanpuraConfig.default())
    sarod = SarodSynth(48_000.0, SarodConfig.new(196.0))
    veena = VeenaSynth(48_000.0, VeenaConfig.new(VeenaVariant.RUDRA, 130.81))
    santoor = SantoorSynth(48_000.0, SantoorConfig.standard_10_courses(261.63))
    ps = PluckedString(48_000.0, StringParams.melody(220.0), 1)
    ps.pluck(0.8)
    tb = TarafBank(48_000.0, TarafConfig(frequencies_hz=[220.0]), 1)

    for bad_out in (
        collections.deque([0.0] * 8),
        (0.0,) * 8,
        None,
        "12345678",
        b"12345678",
        bytearray(b"12345678"),
    ):
        for inst in (tanpura, sarod, veena, santoor, ps):
            with pytest.raises(IndianInstrumentError):
                inst.render_block(bad_out)  # type: ignore[arg-type]
        with pytest.raises(IndianInstrumentError):
            tb.render_block([0.1] * 8, bad_out)  # type: ignore[arg-type]

    # Mutable lists passed into configs must be defensively copied.
    taraf_list = [220.0, 330.0]
    t_cfg = TarafConfig(frequencies_hz=taraf_list)
    taraf_list.clear()
    bank = TarafBank(48_000.0, t_cfg, 1)
    assert bank.len() == 2

    custom_freqs = [130.81, 196.0]
    tuning = TanpuraTuning.custom(custom_freqs)
    custom_freqs.append(999999.0)
    t_synth = TanpuraSynth(48_000.0, TanpuraConfig.new(130.81, tuning))
    assert t_synth.string_count() == 2

    modes = [ModalSpec(freq_hz=200.0, decay_radius=0.98, gain=0.4)]
    body = ModalBodyResonator(48_000.0, modes, 0.7, 0.3)
    modes.clear()
    assert body.mode_count() == 1

    courses = [SantoorCourse(freq_hz=261.63, strings_in_course=2, detune_cents=2.0)]
    scfg = SantoorConfig(courses=courses)
    courses.clear()
    san = SantoorSynth(48_000.0, scfg)
    assert san.course_count() == 1


def test_ftz_and_negative_zero_canonicalized() -> None:
    assert math.copysign(1.0, flush_denormal(-0.0)) > 0.0
    assert flush_denormal(1.0e-35) == 0.0
    assert flush_denormal(-1.0e-35) == 0.0
    assert flush_denormal(1.0e-20) == 1.0e-20


def test_regression_jawari_dc_preserving_and_high_sr_pitch_accuracy() -> None:
    bridge = JawariBridge(
        JawariConfig(
            curvature=0.0,
            grazing_threshold=0.15,
            jiva_thread=0.0,
            brightness=1.0,
            formant_sweep_depth=0.5,
        )
    )
    refl = 0.0
    for _ in range(512):
        refl, _ = bridge.reflect(0.5)
    assert abs(refl - 0.5) < 1e-3

    # Verify high-SR low-pitch strings do not octave-collapse via lag autocorrelation.
    for sr, target_hz in ((48_000.0, 20.0), (192_000.0, 55.0), (384_000.0, 65.41)):
        s = PluckedString(
            sr,
            StringParams(
                freq_hz=target_hz,
                decay=0.9985,
                damping=0.14,
                pluck_pos=0.12,
                bend_smoothing_seconds=0.0,
                jawari=JawariConfig.tanpura(),
            ),
            0x7777,
        )
        s.pluck(0.8)
        expected_lag = round(sr / target_hz)
        total = max(int(sr * 0.20), expected_lag * 4)
        buf = [s.process_sample() for _ in range(total)]
        skip = total // 4
        half_lag = expected_lag // 2

        def _corr(lag: int, data: list[float] = buf, start: int = skip) -> float:
            acc = 0.0
            end = len(data) - lag
            for idx in range(start, end):
                acc += data[idx] * data[idx + lag]
            return acc / float(end - start)

        # Fundamental lag must outperform half-period (octave-collapse) lag,
        # and local fine peak around expected_lag must be within 120 cents.
        c_half = _corr(half_lag)
        best_lag = expected_lag
        best_corr = float("-inf")
        lo_lag = max(4, expected_lag - 30)
        hi_lag = min(len(buf) - skip - 1, expected_lag + 30)
        for lag in range(lo_lag, hi_lag + 1):
            c = _corr(lag)
            if c > best_corr:
                best_corr = c
                best_lag = lag
        assert best_corr > c_half
        est_hz = sr / float(best_lag)
        cents_err = 1200.0 * abs(math.log2(est_hz / target_hz))
        assert cents_err < 120.0


def test_regression_subnormal_and_neg_zero_rejected_before_ftz() -> None:
    tiny = 5e-324
    with pytest.raises(IndianInstrumentError) as exc:
        validate_positive_bounded("grazing_threshold", tiny, 1.0)
    assert exc.value.kind == "OutOfRange"

    with pytest.raises(IndianInstrumentError) as exc:
        JawariBridge(JawariConfig(grazing_threshold=tiny))
    assert exc.value.kind == "OutOfRange"

    with pytest.raises(IndianInstrumentError):
        validate_range("x", -tiny, 0.0, 1.0)

    for val in (-0.0, tiny):
        bank = TarafBank(
            48_000.0,
            TarafConfig(
                frequencies_hz=(261.63,),
                bridge_admittance=val,
                decay=0.998,
                damping=0.1,
                output_gain=val,
            ),
            1,
        )
        assert bank.bridge_admittance() == 0.0
        assert math.copysign(1.0, bank.bridge_admittance()) > 0.0

    santoor = SantoorSynth(
        48_000.0,
        SantoorConfig(
            courses=(
                SantoorCourse(
                    freq_hz=261.63, strings_in_course=3, detune_cents=-0.0
                ),
            )
        ),
    )
    assert santoor.total_strings() == 3


def test_regression_transactional_setters_and_boundary_detuned_frequencies() -> None:
    sitar = SitarSynth(48_000.0, SitarConfig.yaman_11(261.63))
    orig_freq = sitar.baj_effective_freq_hz()
    with pytest.raises(IndianInstrumentError):
        sitar.pluck_baj(440.0, 0.8, 0.99)
    assert sitar.baj_effective_freq_hz() == orig_freq
    with pytest.raises(IndianInstrumentError):
        sitar.pluck_baj(523.25, 0.8, float("nan"))
    assert sitar.baj_effective_freq_hz() == orig_freq

    veena_a = VeenaSynth(48_000.0, VeenaConfig.new(VeenaVariant.RUDRA, 130.81))
    veena_a.pluck_melody(130.81, 0.8)
    veena_b = veena_a.clone()
    with pytest.raises(IndianInstrumentError):
        veena_a.set_gamaka(24.0, float("nan"))
    buf_a = [0.0] * 256
    buf_b = [0.0] * 256
    veena_a.render_block(buf_a)
    veena_b.render_block(buf_b)
    assert buf_a == buf_b

    tanpura = TanpuraSynth(
        48_000.0,
        TanpuraConfig.new(440.0, TanpuraTuning.custom([MAX_STRING_FREQ_HZ] * 4)),
    )
    assert tanpura.string_count() == 4

    santoor = SantoorSynth(
        48_000.0,
        SantoorConfig(
            courses=(
                SantoorCourse(
                    freq_hz=MIN_STRING_FREQ_HZ,
                    strings_in_course=3,
                    detune_cents=15.0,
                ),
                SantoorCourse(
                    freq_hz=MAX_STRING_FREQ_HZ,
                    strings_in_course=3,
                    detune_cents=15.0,
                ),
            )
        ),
    )
    assert santoor.total_strings() == 6


def test_cwe1333_cwe674_and_zero_cve_static_hygiene() -> None:
    forbidden_modules = frozenset(
        {"re", "pickle", "ctypes", "subprocess", "socket", "urllib", "http"}
    )
    forbidden_calls = frozenset({"eval", "exec", "compile", "__import__"})
    pkg_src = Path(__file__).resolve().parents[1] / "src" / "indian_plucked_drone"
    for py_file in pkg_src.rglob("*.py"):
        tree = ast.parse(py_file.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    assert alias.name.split(".")[0] not in forbidden_modules
            elif isinstance(node, ast.ImportFrom):
                if node.module is not None:
                    assert node.module.split(".")[0] not in forbidden_modules
            elif isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
                assert node.func.id not in forbidden_calls
            elif isinstance(node, ast.FunctionDef):
                for inner in ast.walk(node):
                    if (
                        isinstance(inner, ast.Call)
                        and isinstance(inner.func, ast.Name)
                        and inner.func.id == node.name
                    ):
                        raise AssertionError(
                            f"Direct recursion found in {py_file}:{node.name}"
                        )


def test_hostile_invalid_types_and_validator_edge_cases() -> None:
    from indian_plucked_drone import (
        validate_block_len,
        validate_mode_count,
        validate_string_count,
        validate_taraf_count,
    )

    with pytest.raises(IndianInstrumentError):
        validate_range("x", 0.5, 2.0, 1.0)
    with pytest.raises(IndianInstrumentError):
        validate_block_len(-1)
    with pytest.raises(IndianInstrumentError):
        validate_block_len(True)  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        validate_taraf_count(-1)
    with pytest.raises(IndianInstrumentError):
        validate_taraf_count(True)  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        validate_string_count("s", -1)
    with pytest.raises(IndianInstrumentError):
        validate_mode_count(-1)

    with pytest.raises(IndianInstrumentError):
        JawariBridge("bad")  # type: ignore[arg-type]
    jb = JawariBridge(JawariConfig.default())
    with pytest.raises(IndianInstrumentError):
        jb.set_config("bad")  # type: ignore[arg-type]

    with pytest.raises(IndianInstrumentError):
        PluckedString(48_000.0, "bad", 1)  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        PluckedString(
            48_000.0, StringParams(freq_hz=220.0, jawari="bad"), 1  # type: ignore[arg-type]
        )

    with pytest.raises(IndianInstrumentError):
        TarafBank(48_000.0, "bad", 1)  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        TarafBank(48_000.0, TarafConfig(frequencies_hz="bad"), 1)  # type: ignore[arg-type]
    tb = TarafBank(48_000.0, TarafConfig(frequencies_hz=(220.0,)), 1)
    assert tb.string_energy(True) is None  # type: ignore[arg-type]
    assert tb.delay_line_energy(True) is None  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        tb.render_block("bad", [0.0, 0.0])  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        tb.render_block([0.0], [0.0, 0.0])
    with pytest.raises(IndianInstrumentError):
        tb.render_block([float("nan"), 0.0], [0.0, 0.0])

    with pytest.raises(IndianInstrumentError):
        TanpuraTuning(kind="Invalid")
    with pytest.raises(IndianInstrumentError):
        TanpuraTuning(kind="Custom", custom_freqs="bad")  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        TanpuraTuning.custom("bad")  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        TanpuraSynth(48_000.0, "bad")  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        TanpuraSynth(48_000.0, TanpuraConfig(tuning="bad"))  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        TanpuraSynth(48_000.0, TanpuraConfig(jawari="bad"))  # type: ignore[arg-type]

    with pytest.raises(IndianInstrumentError):
        SitarSynth(48_000.0, "bad")  # type: ignore[arg-type]
    sc = SitarConfig.yaman_11(261.63)
    with pytest.raises(IndianInstrumentError):
        SitarSynth(
            48_000.0,
            SitarConfig(
                sa_hz=sc.sa_hz,
                baj_freq_hz=sc.baj_freq_hz,
                chikari_freqs_hz="bad",  # type: ignore[arg-type]
                taraf=sc.taraf,
                jawari=sc.jawari,
            ),
        )
    with pytest.raises(IndianInstrumentError):
        SitarSynth(
            48_000.0,
            SitarConfig(
                sa_hz=sc.sa_hz,
                baj_freq_hz=sc.baj_freq_hz,
                chikari_freqs_hz=sc.chikari_freqs_hz,
                taraf="bad",  # type: ignore[arg-type]
                jawari=sc.jawari,
            ),
        )
    with pytest.raises(IndianInstrumentError):
        SitarSynth(
            48_000.0,
            SitarConfig(
                sa_hz=sc.sa_hz,
                baj_freq_hz=sc.baj_freq_hz,
                chikari_freqs_hz=sc.chikari_freqs_hz,
                taraf=sc.taraf,
                jawari="bad",  # type: ignore[arg-type]
            ),
        )
    sitar = SitarSynth(48_000.0, sc)
    with pytest.raises(IndianInstrumentError):
        sitar.render_block_with_meend("bad", [0.0, 0.0])  # type: ignore[arg-type]

    with pytest.raises(IndianInstrumentError):
        ModalBodyResonator(48_000.0, "bad", 0.5, 0.5)  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        ModalBodyResonator(48_000.0, ["bad"], 0.5, 0.5)  # type: ignore[list-item]
    with pytest.raises(IndianInstrumentError):
        ModalBodyResonator.veena_tumbi(48_000.0, "bad", 0.5)  # type: ignore[arg-type]

    with pytest.raises(IndianInstrumentError):
        SarodSynth(48_000.0, "bad")  # type: ignore[arg-type]
    src = SarodConfig.new(196.0)
    with pytest.raises(IndianInstrumentError):
        SarodSynth(
            48_000.0,
            SarodConfig(
                sa_hz=src.sa_hz,
                baj_freq_hz=src.baj_freq_hz,
                chikari_freqs_hz="bad",  # type: ignore[arg-type]
                taraf=src.taraf,
                jawari=src.jawari,
            ),
        )
    with pytest.raises(IndianInstrumentError):
        SarodSynth(
            48_000.0,
            SarodConfig(
                sa_hz=src.sa_hz,
                baj_freq_hz=src.baj_freq_hz,
                chikari_freqs_hz=src.chikari_freqs_hz,
                taraf=TarafConfig(frequencies_hz=[220.0] * (MAX_TARAF_STRINGS + 1)),
                jawari=src.jawari,
            ),
        )

    with pytest.raises(IndianInstrumentError):
        VeenaSynth(48_000.0, "bad")  # type: ignore[arg-type]
    vc = VeenaConfig.new(VeenaVariant.RUDRA, 130.81)
    with pytest.raises(IndianInstrumentError):
        VeenaSynth(
            48_000.0,
            VeenaConfig(
                variant="bad",  # type: ignore[arg-type]
                sa_hz=vc.sa_hz,
                melody_freq_hz=vc.melody_freq_hz,
                tala_freqs_hz=vc.tala_freqs_hz,
                jawari=vc.jawari,
            ),
        )
    with pytest.raises(IndianInstrumentError):
        VeenaSynth(
            48_000.0,
            VeenaConfig(
                variant=vc.variant,
                sa_hz=vc.sa_hz,
                melody_freq_hz=vc.melody_freq_hz,
                tala_freqs_hz="bad",  # type: ignore[arg-type]
                jawari=vc.jawari,
            ),
        )

    with pytest.raises(IndianInstrumentError):
        SantoorSynth(48_000.0, "bad")  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        SantoorSynth(48_000.0, SantoorConfig(courses="bad"))  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        SantoorSynth(48_000.0, SantoorConfig(courses=["bad"]))  # type: ignore[list-item]

    # Regression #5: Preset factory validation, memoryview rejection, pre-cap Sequence
    for bad_sa in ("bad", None, 10**400, True, float("nan"), 0.0, -50.0, 10.0):
        for fn in (
            TarafConfig.sitar_yaman_11,
            TarafConfig.sitar_bhairav_13,
            TarafConfig.sarod_15,
            SitarConfig.yaman_11,
            SitarConfig.bhairav_13,
            SarodConfig.new,
            SantoorConfig.standard_10_courses,
        ):
            with pytest.raises(IndianInstrumentError):
                fn(bad_sa)  # type: ignore[arg-type]
        with pytest.raises(IndianInstrumentError):
            TanpuraConfig.new(bad_sa, TanpuraTuning.PA_SA_SA_SA)  # type: ignore[arg-type]
        with pytest.raises(IndianInstrumentError):
            VeenaConfig.new(VeenaVariant.RUDRA, bad_sa)  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        VeenaConfig.new("bad", 130.81)  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        TanpuraTuning.custom(range(10**9))
    with pytest.raises(IndianInstrumentError):
        TanpuraTuning.custom(memoryview(b"abcd"))  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        TarafConfig(frequencies_hz=range(10**9))
    with pytest.raises(IndianInstrumentError):
        ModalBodyResonator(48_000.0, range(10**9), 0.5, 0.5)  # type: ignore[arg-type]
    sitar_ok = SitarSynth(48_000.0, SitarConfig.yaman_11(261.63))
    with pytest.raises(IndianInstrumentError):
        sitar_ok.render_block_with_meend(memoryview(b"abcd"), [0.0] * 4)  # type: ignore[arg-type]
    with pytest.raises(IndianInstrumentError):
        sitar_ok.render_block_with_meend(range(10**9), [0.0] * 4)

    # Round-2 Regression #4: validate_int_range/positive_bounded/range + TanpuraTuning
    from indian_plucked_drone.error import (
        I64_MIN,
        validate_int_range,
        validate_positive_bounded,
    )

    for bad_call in (
        lambda: validate_int_range(None, 1, 0, 2),  # type: ignore[arg-type]
        lambda: validate_int_range("i", 1, True, 5),  # type: ignore[arg-type]
        lambda: validate_int_range("i", 1, 0, False),  # type: ignore[arg-type]
        lambda: validate_int_range("i", 1, 5, 1),
        lambda: validate_int_range("i", 0, I64_MIN - 1, 1),
        lambda: validate_int_range("i", 1, 0, U64_MAX + 1),
        lambda: validate_positive_bounded(None, 1.0, 2.0),  # type: ignore[arg-type]
        lambda: validate_positive_bounded("x", 1.0, math.nan),
        lambda: validate_positive_bounded("x", 1.0, 0.0),
        lambda: validate_range(None, 1.0, 0.0, 2.0),  # type: ignore[arg-type]
        lambda: validate_range("x", 1.0, 2.0, 1.0),
        lambda: TanpuraTuning("Custom", ()),
        lambda: TanpuraTuning("Custom", [float("nan"), 110.0]),  # type: ignore[arg-type]
        lambda: TanpuraTuning("Custom", [0.0]),  # type: ignore[arg-type]
        lambda: TanpuraTuning("Custom", [-10.0]),  # type: ignore[arg-type]
        lambda: TanpuraTuning("PaSaSaSa", (110.0,)),
        lambda: TanpuraTuning(None, ()),  # type: ignore[arg-type]
        lambda: TanpuraTuning.PA_SA_SA_SA.resolve_frequencies(0.0),
        lambda: TanpuraTuning.PA_SA_SA_SA.resolve_frequencies(-10.0),
        lambda: TanpuraTuning.PA_SA_SA_SA.resolve_frequencies(float("nan")),
        lambda: TanpuraTuning.PA_SA_SA_SA.resolve_frequencies(MAX_STRING_FREQ_HZ + 1.0),
    ):
        with pytest.raises(IndianInstrumentError):
            bad_call()
