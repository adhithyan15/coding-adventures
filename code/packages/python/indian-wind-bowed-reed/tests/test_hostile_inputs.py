"""Hostile input, Zero-CVE, FTZ, passive stability, defensive-copy, and
transactional rollback tests for ``indian_wind_bowed_reed`` (`IND03`).
"""

from __future__ import annotations

import ast
import math
from collections import deque
from pathlib import Path

from coding_adventures_test_bootstrap import (
    Suite,
    raises,
    register_namespace,
    run_main,
)

from indian_wind_bowed_reed import (
    MAX_BLOCK_SAMPLES,
    MAX_BRIDGE_COUPLING,
    MAX_DELAY_SAMPLES,
    MAX_DRONE_STOPS,
    MAX_FORMANTS,
    MAX_FREQ_HZ,
    MAX_MAIN_STRINGS,
    MAX_POLE_RADIUS,
    MAX_SAMPLE_RATE_HZ,
    MAX_TARAF_STRINGS,
    MAX_VOICES,
    MIN_FREQ_HZ,
    MIN_SAMPLE_RATE_HZ,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    Bansuri,
    BansuriConfig,
    DcBlocker,
    DroneStop,
    FormantBank,
    FormantFilter,
    FormantSpec,
    Harmonium,
    HarmoniumConfig,
    InstrumentError,
    OnePoleLoss,
    PitchExpression,
    ReedBankMode,
    Sarangi,
    SarangiConfig,
    Shehnai,
    ShehnaiConfig,
    SplitMix64,
    TarafStringConfig,
    TuningSystem,
    WaveguideDelay,
    clamp_derived_freq_hz,
    flush_denormal,
    safe_soft_clip,
    validate_block_len,
    validate_bridge_coupling,
    validate_finite,
    validate_frequency_hz,
    validate_pole_radius,
    validate_positive_finite,
    validate_range_finite,
    validate_sample_rate,
    validate_u64,
)

NON_FINITES = (float("nan"), float("inf"), float("-inf"))
TINY_SUBNORMAL = 1.0e-35
HUGE_INTS = (1 << 1025, -(1 << 1025))


def test_exported_constants_match_ind03_contract() -> None:
    assert MIN_SAMPLE_RATE_HZ == 8_000.0
    assert MAX_SAMPLE_RATE_HZ == 384_000.0
    assert MIN_FREQ_HZ == 20.0
    assert MAX_FREQ_HZ == 20_000.0
    assert MAX_TARAF_STRINGS == 36
    assert MAX_VOICES == 32
    assert MAX_BLOCK_SAMPLES == 4_096
    assert MAX_FORMANTS == 16
    assert MAX_MAIN_STRINGS == 3
    assert MAX_DRONE_STOPS == 4
    assert MAX_DELAY_SAMPLES == 24_576
    assert SUBNORMAL_THRESHOLD == 1.0e-30


def test_hostile_non_finite_bool_and_huge_int_rejected() -> None:
    for bad in NON_FINITES:
        with raises(InstrumentError) as exc:
            flush_denormal(bad)
        assert exc.value.kind == "NonFiniteOutput"

        with raises(InstrumentError) as exc:
            safe_soft_clip(bad)
        assert exc.value.kind == "NonFiniteOutput"

        with raises(InstrumentError) as exc:
            clamp_derived_freq_hz(bad, 48_000.0)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "freq_hz"

        with raises(InstrumentError) as exc:
            clamp_derived_freq_hz(440.0, bad)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample_rate_hz"

        with raises(InstrumentError) as exc:
            validate_sample_rate(bad)
        assert exc.value.kind == "NonFiniteInput"

        with raises(InstrumentError) as exc:
            validate_pole_radius("p", bad)
        assert exc.value.kind == "NonFiniteInput"

        with raises(InstrumentError) as exc:
            validate_bridge_coupling("k", bad)
        assert exc.value.kind == "NonFiniteInput"

        b_cfg = BansuriConfig.default_for(48_000.0)
        b_cfg.breath_pressure = bad
        with raises(InstrumentError) as exc:
            Bansuri(b_cfg)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "breath_pressure"

        s_cfg = ShehnaiConfig.default_for(48_000.0)
        s_cfg.reed_stiffness = bad
        with raises(InstrumentError) as exc:
            Shehnai(s_cfg)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "reed_stiffness"

        h_cfg = HarmoniumConfig.default_for(48_000.0)
        h_cfg.bellows_capacity = bad
        with raises(InstrumentError) as exc:
            Harmonium(h_cfg)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "bellows_capacity"

        sar_cfg = SarangiConfig.default_for(48_000.0)
        sar_cfg.bow_force = bad
        with raises(InstrumentError) as exc:
            Sarangi(sar_cfg)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "bow_force"

    for bad_val in (True, False, *HUGE_INTS, "not-a-num", None):
        with raises(InstrumentError) as exc:
            validate_finite("x", bad_val)  # type: ignore[arg-type]
        assert exc.value.kind == "NonFiniteInput"

        with raises(InstrumentError) as exc:
            flush_denormal(bad_val)  # type: ignore[arg-type]
        assert exc.value.kind == "NonFiniteOutput"

        with raises(InstrumentError) as exc:
            safe_soft_clip(bad_val)  # type: ignore[arg-type]
        assert exc.value.kind == "NonFiniteOutput"


def test_hostile_bool_and_u64_bounds_rejected() -> None:
    for bad_u64 in (True, False, -1, U64_MAX + 1, 1.5, "42"):
        with raises(InstrumentError):
            validate_u64("seed", bad_u64)  # type: ignore[arg-type]
        with raises(InstrumentError):
            SplitMix64(bad_u64)  # type: ignore[arg-type]

    for bad_int in (True, False, -1, 1.5):
        with raises(InstrumentError):
            validate_block_len(bad_int)  # type: ignore[arg-type]
        with raises(InstrumentError):
            WaveguideDelay(bad_int)  # type: ignore[arg-type]


def test_hostile_subnormals_rejected_and_bounds_checked_before_ftz() -> None:
    with raises(InstrumentError) as exc:
        validate_sample_rate(0.0)
    assert exc.value.kind == "ZeroDivision"

    with raises(InstrumentError) as exc:
        validate_sample_rate(TINY_SUBNORMAL)
    assert exc.value.kind == "SubnormalInput"

    with raises(InstrumentError) as exc:
        validate_positive_finite("x", -1.0)
    assert exc.value.kind == "OutOfRange"

    with raises(InstrumentError) as exc:
        validate_positive_finite("x", 0.0)
    assert exc.value.kind == "OutOfRange"

    with raises(InstrumentError) as exc:
        validate_positive_finite("x", TINY_SUBNORMAL)
    assert exc.value.kind == "SubnormalInput"

    # Bounds checked BEFORE FTZ: -1e-35 must be rejected for [0.0, 1.0]
    with raises(InstrumentError) as exc:
        validate_range_finite("x", -TINY_SUBNORMAL, 0.0, 1.0)
    assert exc.value.kind == "OutOfRange"

    # Bounds checked BEFORE FTZ: +1e-35 must be rejected for [0.1, 1.0]
    with raises(InstrumentError) as exc:
        validate_range_finite("x", TINY_SUBNORMAL, 0.1, 1.0)
    assert exc.value.kind == "OutOfRange"

    b_cfg = BansuriConfig.default_for(48_000.0)
    b_cfg.base_freq_hz = TINY_SUBNORMAL
    with raises(InstrumentError) as exc:
        b_cfg.validate()
    assert exc.value.kind == "SubnormalInput"
    assert exc.value.field == "base_freq_hz"

    s_cfg = ShehnaiConfig.default_for(48_000.0)
    s_cfg.reed_stiffness = TINY_SUBNORMAL
    with raises(InstrumentError) as exc:
        s_cfg.validate()
    assert exc.value.kind == "SubnormalInput"
    assert exc.value.field == "reed_stiffness"

    bad_formant = FormantSpec(
        freq_hz=TINY_SUBNORMAL, bandwidth_hz=100.0, gain=1.0
    )
    with raises(InstrumentError) as exc:
        bad_formant.validate(48_000.0)
    assert exc.value.kind == "SubnormalInput"
    assert exc.value.field == "formant.freq_hz"

    # Stored fields allowing 0.0 must canonicalize -0.0 and < 1e-30 to +0.0
    canon_b = BansuriConfig.default_for(48_000.0)
    canon_b.breath_pressure = -0.0
    canon_b.breath_noise_level = TINY_SUBNORMAL
    canon_b.bore_damping = -0.0
    canon_b.meend_glide_seconds = TINY_SUBNORMAL
    canon_b.gamaka_rate_hz = -0.0
    canon_b.gamaka_depth_cents = TINY_SUBNORMAL
    out_b = canon_b.validate()
    for val in (
        out_b.breath_pressure,
        out_b.breath_noise_level,
        out_b.bore_damping,
        out_b.meend_glide_seconds,
        out_b.gamaka_rate_hz,
        out_b.gamaka_depth_cents,
    ):
        assert val == 0.0
        assert math.copysign(1.0, val) > 0.0

    canon_sar = SarangiConfig.default_for(48_000.0)
    canon_sar.bow_velocity = -0.0
    canon_sar.bridge_coupling = TINY_SUBNORMAL
    canon_sar.taraf_strings[0].coupling = -TINY_SUBNORMAL
    out_sar = canon_sar.validate()
    for val in (
        out_sar.bow_velocity,
        out_sar.bridge_coupling,
        out_sar.taraf_strings[0].coupling,
    ):
        assert val == 0.0
        assert math.copysign(1.0, val) > 0.0


def test_hostile_strict_bounds_cwe_400_and_passive_stability() -> None:
    with raises(InstrumentError):
        validate_sample_rate(7_999.99)
    with raises(InstrumentError):
        validate_sample_rate(384_000.01)
    assert validate_sample_rate(8_000.0) == 8_000.0
    assert validate_sample_rate(384_000.0) == 384_000.0

    for bad_p in (1.0, -1.0, MAX_POLE_RADIUS + 0.00005):
        with raises(InstrumentError):
            validate_pole_radius("p", bad_p)
    for bad_dc in (0.94, 1.0, float("nan")):
        with raises(InstrumentError):
            DcBlocker(bad_dc)
    for bad_k in (1.0, -1.0, MAX_BRIDGE_COUPLING + 0.001):
        with raises(InstrumentError):
            validate_bridge_coupling("k", bad_k)

    with raises(InstrumentError) as exc:
        WaveguideDelay(0)
    assert exc.value.kind == "OutOfRange"
    with raises(InstrumentError) as exc:
        WaveguideDelay(MAX_DELAY_SAMPLES + 1)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_DELAY_SAMPLES"

    too_many_formants = [
        FormantSpec(freq_hz=400.0, bandwidth_hz=100.0, gain=1.0)
        for _ in range(MAX_FORMANTS + 1)
    ]
    with raises(InstrumentError) as exc:
        FormantBank(too_many_formants, 48_000.0)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_FORMANTS"
    assert exc.value.actual == 17
    assert exc.value.max == 16

    sar_cfg = SarangiConfig.default_for(48_000.0)
    sar_cfg.taraf_strings = [
        TarafStringConfig(freq_hz=261.63, damping=0.1, coupling=0.5)
        for _ in range(MAX_TARAF_STRINGS + 1)
    ]
    with raises(InstrumentError) as exc:
        Sarangi(sar_cfg)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_TARAF_STRINGS"
    assert exc.value.actual == 37
    assert exc.value.max == 36

    too_big = [0.0] * (MAX_BLOCK_SAMPLES + 1)
    instruments = (
        Bansuri(BansuriConfig.default_for(48_000.0)),
        Shehnai(ShehnaiConfig.default_for(48_000.0)),
        Harmonium(HarmoniumConfig.default_for(48_000.0)),
        Sarangi(SarangiConfig.default_for(48_000.0)),
    )
    for inst in instruments:
        with raises(InstrumentError) as exc:
            inst.render_block(too_big)
        assert exc.value.kind == "LimitExceeded"
        assert exc.value.limit == "MAX_BLOCK_SAMPLES"
        assert exc.value.actual == 4097
        assert exc.value.max == 4096


def test_hostile_output_types_rejected_before_mutation() -> None:
    bad_outputs: list[object] = [
        deque([0.0] * 16),
        (0.0,) * 16,
        None,
        "0" * 16,
        b"\x00" * 16,
        bytearray(16),
        [0.0] * (MAX_BLOCK_SAMPLES + 1),
    ]
    cfg_b = BansuriConfig.default_for(48_000.0)
    b1 = Bansuri(cfg_b)
    b2 = Bansuri(cfg_b)
    for bad_out in bad_outputs:
        with raises(InstrumentError):
            b1.render_block(bad_out)  # type: ignore[arg-type]

    out1 = [0.0] * 128
    out2 = [0.0] * 128
    b1.render_block(out1)
    b2.render_block(out2)
    assert out1 == out2


def test_defensive_copy_of_mutable_list_inputs() -> None:
    s_cfg = ShehnaiConfig.default_for(48_000.0)
    caller_formants = list(s_cfg.formants)
    s_cfg.formants = caller_formants
    shehnai = Shehnai(s_cfg)
    caller_formants.clear()
    assert shehnai.formant_count() == 4

    sar_cfg = SarangiConfig.default_for(48_000.0)
    caller_taraf = list(sar_cfg.taraf_strings)
    caller_main = list(sar_cfg.main_string_freqs_hz)
    sar_cfg.taraf_strings = caller_taraf
    sar_cfg.main_string_freqs_hz = caller_main
    sarangi = Sarangi(sar_cfg)
    caller_taraf.clear()
    caller_main[0] = 9999.0
    assert sarangi.taraf_count() == 11

    new_taraf = [TarafStringConfig(freq_hz=261.63, damping=0.1, coupling=0.5)]
    sarangi.set_taraf_strings(new_taraf)
    new_taraf.clear()
    assert sarangi.taraf_count() == 1


def test_transactional_fail_closed_setters_preserve_state_on_error() -> None:
    # Bansuri
    cfg_b = BansuriConfig.default_for(48_000.0)
    b1 = Bansuri(cfg_b)
    b2 = Bansuri(cfg_b)
    for call in (
        lambda: b1.set_breath_pressure(float("nan")),
        lambda: b1.set_target_frequency(50_000.0),
        lambda: b1.set_meend_cents(10_000.0),
        lambda: b1.set_gamaka(-1.0, 10.0),
        lambda: b1.trigger_murki(10.0, TINY_SUBNORMAL),
    ):
        with raises(InstrumentError):
            call()
    out1 = [0.0] * 256
    out2 = [0.0] * 256
    b1.render_block(out1)
    b2.render_block(out2)
    assert out1 == out2

    # Harmonium
    cfg_h = HarmoniumConfig.default_for(48_000.0)
    h1 = Harmonium(cfg_h)
    h2 = Harmonium(cfg_h)
    h1.pump_bellows(0.9)
    h2.pump_bellows(0.9)
    for call in (
        lambda: h1.note_on(22, 0, 0.8),
        lambda: h1.note_on(0, 0, float("inf")),
        lambda: h1.set_reed_bank(ReedBankMode.TRIPLE, 100.0, True),
        lambda: h1.set_drone_stop(
            MAX_DRONE_STOPS,
            DroneStop(enabled=True, degree=0, octave_offset=0, gain=0.5),
        ),
    ):
        with raises(InstrumentError):
            call()
    h1.render_block(out1)
    h2.render_block(out2)
    assert out1 == out2

    # Sarangi
    cfg_s = SarangiConfig.default_for(48_000.0)
    s1 = Sarangi(cfg_s)
    s2 = Sarangi(cfg_s)
    too_many_taraf = [
        TarafStringConfig(freq_hz=220.0, damping=0.1, coupling=0.5)
        for _ in range(MAX_TARAF_STRINGS + 1)
    ]
    for call in (
        lambda: s1.select_main_string(3),
        lambda: s1.set_bow(0.5, float("nan")),
        lambda: s1.set_bridge_coupling(1.0),
        lambda: s1.set_taraf_strings(too_many_taraf),
    ):
        with raises(InstrumentError):
            call()
    s1.render_block(out1)
    s2.render_block(out2)
    assert out1 == out2


def test_dc_preserving_loss_and_zero_dc_formant_filters() -> None:
    loss = OnePoleLoss(0.9)
    y = 0.0
    for _ in range(500):
        y = loss.process(0.5)
    assert abs(y - 0.5) < 1e-10, f"OnePoleLoss must preserve DC: {y}"

    formant = FormantFilter(
        FormantSpec(freq_hz=1_000.0, bandwidth_hz=120.0, gain=1.5),
        48_000.0,
    )
    assert formant.pole_radius() < 1.0
    fy = 0.0
    for _ in range(6_000):
        fy = formant.process(0.5)
    assert abs(fy) < 1e-12, f"FormantFilter must reject DC: {fy}"

    h = Harmonium(HarmoniumConfig.default_for(48_000.0))
    h.set_tuning(TuningSystem.TWELVE_TET)
    with raises(InstrumentError):
        h.tuning_freq_hz(12, 0)
    assert h.tuning_freq_hz(11, 0) > 0.0


def test_regression_public_sample_rate_validation_across_all_apis() -> None:
    bad_rates = (
        0.0,
        -48_000.0,
        100.0,
        7_999.99,
        384_000.01,
        TINY_SUBNORMAL,
        float("nan"),
        float("inf"),
        float("-inf"),
    )
    spec = FormantSpec(freq_hz=600.0, bandwidth_hz=100.0, gain=1.0)
    taraf = TarafStringConfig(freq_hz=261.63, damping=0.1, coupling=0.5)

    with raises(InstrumentError) as exc:
        clamp_derived_freq_hz(440.0, 0.0)
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "sample_rate_hz"

    for sr in bad_rates:
        with raises(InstrumentError):
            clamp_derived_freq_hz(440.0, sr)
        with raises(InstrumentError):
            validate_frequency_hz("f", 440.0, sr)
        with raises(InstrumentError):
            spec.validate(sr)
        with raises(InstrumentError):
            FormantFilter(spec, sr)
        with raises(InstrumentError):
            FormantBank([spec], sr)
        with raises(InstrumentError):
            FormantBank([], sr)
        with raises(InstrumentError):
            PitchExpression(sr, 440.0, 0.05, 5.0, 10.0)
        with raises(InstrumentError):
            taraf.validate(sr)


def test_regression_harmonium_set_tuning_retunes_and_prunes_out_of_domain() -> None:
    cfg = HarmoniumConfig.default_for(48_000.0)
    h = Harmonium(cfg)
    h.pump_bellows(1.0)
    h.set_pump_rate(1.5)

    h.note_on(7, 0, 0.8)
    h.note_on(21, 0, 0.9)
    assert h.active_voice_count() == 2

    h.set_drone_stop(
        0, DroneStop(enabled=True, degree=21, octave_offset=0, gain=0.8)
    )
    h.set_drone_stop(
        1, DroneStop(enabled=True, degree=7, octave_offset=0, gain=0.6)
    )

    h.set_tuning(TuningSystem.TWELVE_TET)
    assert h.tuning() is TuningSystem.TWELVE_TET
    assert h.active_voice_count() == 1

    d0 = h.drone_stop(0)
    assert not d0.enabled
    assert d0.degree < 12

    d1 = h.drone_stop(1)
    assert d1.enabled
    assert d1.degree == 7

    block = [0.0] * 256
    h.render_block(block)
    assert all(math.isfinite(s) for s in block)

    # Regression #6: Reject memoryview byte buffers in validate_sequence
    with raises(InstrumentError):
        SarangiConfig(
            sample_rate_hz=48_000.0,
            main_string_freqs_hz=memoryview(b"abc"),  # type: ignore[arg-type]
        ).validate()

    # Round-2 Regression #5: validator bounds and non-str field checks
    from indian_wind_bowed_reed.error import (
        I64_MIN,
        max_derived_freq_hz,
        validate_int_range,
        validate_positive_range_finite,
        validate_range_finite,
    )

    for bad_call in (
        lambda: validate_range_finite(None, 1.0, 0.0, 2.0),  # type: ignore[arg-type]
        lambda: validate_range_finite("x", 1.0, math.nan, 2.0),
        lambda: validate_range_finite("x", 1.0, 0.0, None),  # type: ignore[arg-type]
        lambda: validate_range_finite("x", 1.0, 2.0, 1.0),
        lambda: validate_range_finite("x", 1.0, 0.0, 10**400),  # type: ignore[arg-type]
        lambda: validate_positive_range_finite(None, 1.0, 0.1, 2.0),  # type: ignore[arg-type]
        lambda: validate_positive_range_finite("x", 1.0, math.nan, 2.0),
        lambda: validate_positive_range_finite("x", 1.0, 2.0, 1.0),
        lambda: validate_positive_range_finite("x", 1.0, True, 2.0),  # type: ignore[arg-type]
        lambda: validate_int_range(None, 1, 0, 2),  # type: ignore[arg-type]
        lambda: validate_int_range("i", 1, True, 5),  # type: ignore[arg-type]
        lambda: validate_int_range("i", 1, 0, False),  # type: ignore[arg-type]
        lambda: validate_int_range("i", 1, 5, 1),
        lambda: validate_int_range("i", 0, I64_MIN - 1, 1),
        lambda: validate_int_range("i", 1, 0, U64_MAX + 1),
        lambda: max_derived_freq_hz(0.0),
        lambda: max_derived_freq_hz(math.nan),
        lambda: max_derived_freq_hz(True),  # type: ignore[arg-type]
    ):
        with raises(InstrumentError):
            bad_call()


def test_zero_cve_ast_hygiene() -> None:
    src_dir = (
        Path(__file__).resolve().parents[1] / "src" / "indian_wind_bowed_reed"
    )
    forbidden_modules = {"re", "pickle", "ctypes", "subprocess", "os", "sys"}
    forbidden_calls = {"eval", "exec", "__import__", "compile"}

    for py_file in sorted(src_dir.glob("*.py")):
        tree = ast.parse(py_file.read_text(encoding="utf-8"), filename=str(py_file))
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
                fn_name = node.name
                for child in ast.walk(node):
                    if (
                        isinstance(child, ast.Call)
                        and isinstance(child.func, ast.Name)
                        and child.func.id == fn_name
                    ):
                        raise AssertionError(
                            f"Direct recursion detected in {py_file.name}:{fn_name}"
                        )


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "indian-wind-bowed-reed/test_hostile_inputs", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
