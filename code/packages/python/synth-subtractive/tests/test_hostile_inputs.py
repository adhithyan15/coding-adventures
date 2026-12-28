"""Hostile-input security test suite for ``synth_subtractive`` (`SYN01`).

Covers CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-681, and CWE-1333,
strict transactional error atomicity, Python container/aliasing guards, and
FTZ canonicalization before/after range checks.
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

from synth_subtractive import (
    MAX_BLOCK_FRAMES,
    MAX_UNISON,
    MAX_VOICES,
    SUBNORMAL_THRESHOLD,
    AdsrConfig,
    AdsrEnvelope,
    AdsrStage,
    FilterMode,
    LadderFilter,
    LadderFilterConfig,
    Lfo,
    LfoConfig,
    LfoWaveform,
    OscWaveform,
    PolyBlepOscConfig,
    PolyBlepOscillator,
    StealPolicy,
    SubtractiveSynth,
    SubtractiveSynthConfig,
    SynthError,
    VoiceAllocator,
    ZdfSvfConfig,
    ZdfSvfFilter,
    flush_denormal,
    validate_finite,
    validate_range,
)

NON_FINITES = (float("nan"), float("inf"), float("-inf"))


def test_cwe20_369_400_sample_rate_bool_huge_int_and_block_limits() -> None:
    for bad_sr in (
        0.0,
        -0.0,
        -48_000.0,
        0.5,
        384_000.01,
        *NON_FINITES,
        True,
        False,
        10**500,
        -(10**500),
        "48000",
    ):
        with raises(SynthError):
            PolyBlepOscillator(bad_sr, PolyBlepOscConfig())  # type: ignore[arg-type]
        with raises(SynthError):
            ZdfSvfFilter(bad_sr, ZdfSvfConfig())  # type: ignore[arg-type]
        with raises(SynthError):
            LadderFilter(bad_sr, LadderFilterConfig())  # type: ignore[arg-type]
        with raises(SynthError):
            AdsrEnvelope(bad_sr, AdsrConfig())  # type: ignore[arg-type]
        with raises(SynthError):
            Lfo(bad_sr, LfoConfig())  # type: ignore[arg-type]
        with raises(SynthError):
            SubtractiveSynth(bad_sr, SubtractiveSynthConfig())  # type: ignore[arg-type]

    with raises(SynthError) as exc:
        PolyBlepOscillator(0.0, PolyBlepOscConfig())
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "sample_rate_hz"

    osc = PolyBlepOscillator(48_000.0, PolyBlepOscConfig())
    too_long = [99.0] * (MAX_BLOCK_FRAMES + 1)
    with raises(SynthError) as exc:
        osc.process_block(too_long)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BLOCK_FRAMES"
    assert all(v == 99.0 for v in too_long)

    empty: list[float] = []
    osc.process_block(empty)
    empty_l: list[float] = []
    empty_r: list[float] = []
    osc.render_stereo_block(empty_l, empty_r)

    with raises(SynthError) as exc:
        osc.render_stereo_block([1.0] * 16, [2.0] * 15)
    assert exc.value.kind == "ShapeMismatch"


def test_cwe20_hostile_containers_and_aliased_buffers_atomic() -> None:
    osc = PolyBlepOscillator(48_000.0, PolyBlepOscConfig())
    osc.next_stereo_sample()
    snap_phase = osc._voices[0].phase

    for bad_buf in (None, (0.0, 0.0), deque([0.0, 0.0]), "ab", b"ab", bytearray(b"ab")):
        with raises(SynthError) as exc:
            osc.process_block(bad_buf)
        assert exc.value.kind == "ShapeMismatch"
        assert osc._voices[0].phase == snap_phase

        with raises(SynthError) as exc:
            osc.render_stereo_block(bad_buf, [0.0, 0.0])
        assert exc.value.kind == "ShapeMismatch"
        assert osc._voices[0].phase == snap_phase

    # Aliased stereo buffers [buf, buf] rejected before mutating state
    shared = [1.0, 2.0, 3.0, 4.0]
    with raises(SynthError) as exc:
        osc.render_stereo_block(shared, shared)
    assert exc.value.kind == "ShapeMismatch"
    assert shared == [1.0, 2.0, 3.0, 4.0]
    assert osc._voices[0].phase == snap_phase

    synth = SubtractiveSynth(48_000.0, SubtractiveSynthConfig())
    synth.note_on(0, 60, 0.8)
    for bad_buf in (None, (0.0, 0.0), deque([0.0, 0.0]), bytearray(b"abcd")):
        with raises(SynthError):
            synth.render_block(bad_buf, [0.0, 0.0])
    with raises(SynthError):
        synth.render_block(shared, shared)
    assert shared == [1.0, 2.0, 3.0, 4.0]
    assert synth.active_voices() == 1

    svf = ZdfSvfFilter(48_000.0, ZdfSvfConfig())
    svf.process_sample(0.5)
    e_before = svf.total_energy_sq()
    for bad_buf in (None, (0.0, 0.0), deque([0.0, 0.0]), bytearray(b"ab")):
        with raises(SynthError):
            svf.process_block([0.1, 0.2], bad_buf)
        with raises(SynthError):
            svf.process_block_in_place(bad_buf)
    assert svf.total_energy_sq() == e_before


def test_cwe20_ftz_before_after_range_checks() -> None:
    # Negative subnormal -5e-324 MUST be rejected on [0.0, ...] before FTZ flush!
    with raises(SynthError) as exc:
        validate_range("x", -5.0e-324, 0.0, 1.0)
    assert exc.value.kind == "OutOfRange"

    with raises(SynthError):
        AdsrEnvelope(48_000.0, AdsrConfig(attack_seconds=-5.0e-324))
    with raises(SynthError):
        AdsrEnvelope(48_000.0, AdsrConfig(sustain_level=-5.0e-324))
    with raises(SynthError):
        Lfo(48_000.0, LfoConfig(rate_hz=-5.0e-324))
    with raises(SynthError):
        ZdfSvfFilter(48_000.0, ZdfSvfConfig(resonance=-5.0e-324))
    with raises(SynthError):
        PolyBlepOscillator(48_000.0, PolyBlepOscConfig(detune_cents=-5.0e-324))

    # -0.0 and positive subnormal 5e-324 canonicalize to +0.0 on [0.0, ...]
    for val in (-0.0, 5.0e-324, 1.0e-31):
        res = validate_range("x", val, 0.0, 1.0)
        assert res == 0.0
        assert math.copysign(1.0, res) > 0.0

    # Direct FTZ verification
    for val in (5.0e-324, -0.0, 1.0e-31):
        out = flush_denormal(val)
        assert out == 0.0
        assert math.copysign(1.0, out) > 0.0
    assert validate_finite("f", -0.0) == 0.0
    for bad in (*NON_FINITES, True, 10**500):
        with raises(SynthError) as exc:
            flush_denormal(bad)  # type: ignore[arg-type]
        assert exc.value.kind == "NonFiniteOutput"


def test_cwe20_oscillator_filter_bounds_and_subnormals() -> None:
    sr = 48_000.0
    for bad_duty in (0.0499, 0.9501, -0.5, 1.5, *NON_FINITES):
        with raises(SynthError):
            PolyBlepOscillator(sr, PolyBlepOscConfig(duty_cycle=bad_duty))

    for ok_duty in (0.05, 0.5, 0.95):
        PolyBlepOscillator(
            sr, PolyBlepOscConfig(waveform=OscWaveform.SQUARE, duty_cycle=ok_duty)
        )

    with raises(SynthError) as exc:
        PolyBlepOscillator(sr, PolyBlepOscConfig(unison_voices=0))
    assert exc.value.kind == "ZeroDimension"
    with raises(SynthError) as exc:
        PolyBlepOscillator(sr, PolyBlepOscConfig(unison_voices=MAX_UNISON + 1))
    assert exc.value.kind == "LimitExceeded"

    for bad_freq in (0.0, -100.0, 0.005, 0.496 * sr, *NON_FINITES):
        with raises(SynthError):
            PolyBlepOscillator(sr, PolyBlepOscConfig(freq_hz=bad_freq))

    for bad_fc in (0.0, -20.0, 19.999, 0.4501 * sr, *NON_FINITES):
        with raises(SynthError):
            ZdfSvfFilter(sr, ZdfSvfConfig(cutoff_hz=bad_fc))
        with raises(SynthError):
            LadderFilter(sr, LadderFilterConfig(cutoff_hz=bad_fc))

    with raises(SynthError):
        ZdfSvfFilter(40.0, ZdfSvfConfig(cutoff_hz=20.0))

    for bad_res in (-0.01, 0.996, 1.0, *NON_FINITES):
        with raises(SynthError):
            ZdfSvfFilter(sr, ZdfSvfConfig(resonance=bad_res))
    for bad_res in (-0.01, 0.991, 1.0, *NON_FINITES):
        with raises(SynthError):
            LadderFilter(sr, LadderFilterConfig(resonance=bad_res))
    for bad_drv in (0.0, 0.09, -1.0, 10.01, *NON_FINITES):
        with raises(SynthError):
            ZdfSvfFilter(sr, ZdfSvfConfig(drive=bad_drv))
        with raises(SynthError):
            LadderFilter(sr, LadderFilterConfig(drive=bad_drv))

    for test_sr in (45.0, 1_000.0, 48_000.0, 384_000.0):
        for fc in (20.0, 0.45 * test_sr):
            svf = ZdfSvfFilter(
                test_sr,
                ZdfSvfConfig(cutoff_hz=fc, resonance=0.995, drive=10.0),
            )
            lad = LadderFilter(
                test_sr,
                LadderFilterConfig(cutoff_hz=fc, resonance=0.99, drive=10.0),
            )
            assert svf.g_coeff() == 0.0 or svf.g_coeff() >= SUBNORMAL_THRESHOLD
            assert lad.g_coeff() == 0.0 or lad.g_coeff() >= SUBNORMAL_THRESHOLD


def test_cwe190_681_extreme_finite_samples_and_transactional_atomicity() -> None:
    extreme = [
        1.7976931348623157e308,
        -1.7976931348623157e308,
        1.0e250,
        -1.0e250,
        1.0e-310,
        -1.0e-310,
        5.0e-324,
        -0.0,
        0.0,
        1.0,
        -1.0,
    ]
    for mode in FilterMode:
        svf = ZdfSvfFilter(
            48_000.0,
            ZdfSvfConfig(
                mode=mode, cutoff_hz=0.45 * 48_000.0, resonance=0.995, drive=10.0
            ),
        )
        lad = LadderFilter(
            48_000.0,
            LadderFilterConfig(
                mode=mode, cutoff_hz=0.45 * 48_000.0, resonance=0.99, drive=10.0
            ),
        )
        out_svf = [0.0] * len(extreme)
        out_lad = [0.0] * len(extreme)
        svf.process_block(extreme, out_svf)
        lad.process_block(extreme, out_lad)
        for y in out_svf + out_lad:
            assert math.isfinite(y)
            assert y == 0.0 or abs(y) >= SUBNORMAL_THRESHOLD
            if y == 0.0:
                assert math.copysign(1.0, y) > 0.0

    # Transactional atomicity on mid-block NaN
    svf = ZdfSvfFilter(48_000.0, ZdfSvfConfig())
    svf.process_sample(0.75)
    e_before = svf.total_energy_sq()
    sentinel = [42.5] * 4
    with raises(SynthError) as exc:
        svf.process_block([0.5, -0.5, float("nan"), 0.25], sentinel)
    assert exc.value.kind == "NonFiniteInput"
    assert sentinel == [42.5] * 4
    assert svf.total_energy_sq() == e_before

    lad = LadderFilter(48_000.0, LadderFilterConfig())
    lad.process_sample(0.75)
    lad_e = lad.total_energy_sq()
    in_place = [0.5, -0.5, float("inf"), 0.25]
    with raises(SynthError):
        lad.process_block_in_place(in_place)
    assert in_place[0] == 0.5
    assert in_place[1] == -0.5
    assert math.isinf(in_place[2])
    assert in_place[3] == 0.25
    assert lad.total_energy_sq() == lad_e


def test_voice_allocator_mpe_isolation_and_regressions() -> None:
    with raises(SynthError) as exc:
        VoiceAllocator(0, StealPolicy.OLDEST)
    assert exc.value.kind == "ZeroDimension"
    with raises(SynthError) as exc:
        VoiceAllocator(MAX_VOICES + 1, StealPolicy.OLDEST)
    assert exc.value.kind == "LimitExceeded"

    synth = SubtractiveSynth(48_000.0, SubtractiveSynthConfig(max_voices=MAX_VOICES))
    for bad in (
        lambda: synth.note_on(16, 60, 0.8),
        lambda: synth.note_on(0, 128, 0.8),
        lambda: synth.note_on(0, 60, -0.1),
        lambda: synth.note_on(0, 60, 1.1),
        lambda: synth.note_on(0, 60, float("nan")),
        lambda: synth.set_pitch_bend(0, 96.01),
        lambda: synth.set_pitch_bend(0, -96.01),
        lambda: synth.set_pitch_bend(0, float("nan")),
        lambda: synth.set_aftertouch(0, 1.01),
        lambda: synth.set_cc74(0, -0.01),
        lambda: synth.note_on(True, 60, 0.8),  # type: ignore[arg-type]
        lambda: synth.note_on(0, False, 0.8),  # type: ignore[arg-type]
    ):
        with raises(SynthError):
            bad()

    # Velocity 0.0 triggers note_off
    synth.note_on(0, 0, 1.0)
    synth.set_pitch_bend(0, -96.0)
    synth.note_on(1, 127, 1.0)
    synth.set_pitch_bend(1, 96.0)
    left = [0.0] * 128
    right = [0.0] * 128
    synth.render_block(left, right)
    assert all(math.isfinite(x) for x in left + right)
    synth.note_on(0, 0, 0.0)
    assert not synth.voice_slots()[0].held

    # Ultra-short non-zero attack_seconds must not overflow
    env = AdsrEnvelope(
        1.0,
        AdsrConfig(
            attack_seconds=1.0e-309,
            decay_seconds=0.0,
            sustain_level=0.75,
            release_seconds=0.0,
        ),
    )
    env.trigger(True)
    assert env.stage() is AdsrStage.SUSTAIN
    assert env.next_sample() == 0.75

    # Cross-channel MPE isolation and poly key aftertouch preservation
    alloc = VoiceAllocator(2, StealPolicy.OLDEST)
    s0, _ = alloc.allocate(1, 60, 0.8)
    alloc.set_channel_pitch_bend(1, 48.0)
    alloc.set_channel_aftertouch(1, 0.95)
    alloc.set_channel_cc74(1, 0.88)
    alloc.release(1, 60)
    alloc.mark_idle(s0)
    s_new, _ = alloc.allocate(2, 64, 0.8)
    assert alloc.slots()[s_new].pitch_bend_semitones == 0.0
    assert alloc.slots()[s_new].aftertouch == 0.0
    assert alloc.slots()[s_new].cc74 == 0.0

    mpe = SubtractiveSynth(48_000.0, SubtractiveSynthConfig())
    mpe.note_on(0, 60, 0.8)
    mpe.set_note_aftertouch(0, 60, 0.92)
    mpe.note_on(0, 64, 0.8)
    assert mpe.voice_slots()[0].aftertouch == 0.92
    assert mpe.voice_slots()[1].aftertouch == 0.0

    # Zero-duration ADSR & S&H bounds
    zenv = AdsrEnvelope(
        48_000.0,
        AdsrConfig(
            attack_seconds=0.0,
            decay_seconds=0.0,
            sustain_level=0.6,
            release_seconds=0.0,
        ),
    )
    zenv.trigger(True)
    assert zenv.stage() is AdsrStage.SUSTAIN
    assert zenv.next_sample() == 0.6
    zenv.release()
    assert zenv.stage() is AdsrStage.IDLE
    assert zenv.next_sample() == 0.0

    lfo = Lfo(
        48_000.0,
        LfoConfig(
            waveform=LfoWaveform.SAMPLE_AND_HOLD,
            rate_hz=10.0,
            bipolar=False,
            seed=7,
        ),
    )
    for _ in range(1000):
        v = lfo.next_sample()
        assert 0.0 <= v <= 1.0

    # Regression #1: LFO phase wrapping when rate_hz >= sample_rate_hz + memoryview
    for wf in LfoWaveform:
        hi_lfo = Lfo(1.0, LfoConfig(waveform=wf, rate_hz=100.0, bipolar=True))
        for _ in range(32):
            val = hi_lfo.next_sample()
            assert math.isfinite(val) and -1.0 <= val <= 1.0
    svf_mv = ZdfSvfFilter(48_000.0, ZdfSvfConfig())
    with raises(SynthError):
        svf_mv.process_block(memoryview(b"abcd"), [0.0] * 4)

    # Regression Round-2 #3: validate_range/validate_finite bounds & field validation
    for bad_Call in (
        lambda: validate_range("x", 0.5, float("nan"), float("nan")),
        lambda: validate_range("x", 0.5, None, 1.0),  # type: ignore[arg-type]
        lambda: validate_range("x", 0.5, 2.0, 1.0),
        lambda: validate_range(123, 0.5, 0.0, 1.0),  # type: ignore[arg-type]
        lambda: validate_finite(None, 0.5),  # type: ignore[arg-type]
    ):
        with raises(SynthError):
            bad_Call()


def test_cwe1333_674_static_source_cleanliness() -> None:
    src_dir = Path(__file__).resolve().parents[1] / "src" / "synth_subtractive"
    banned_imports = {"re", "pickle", "ctypes", "subprocess"}
    for py_file in src_dir.glob("*.py"):
        tree = ast.parse(py_file.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    assert alias.name.split(".")[0] not in banned_imports
            elif isinstance(node, ast.ImportFrom) and node.module:
                assert node.module.split(".")[0] not in banned_imports
            elif isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
                assert node.func.id not in {"eval", "exec", "compile"}


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "synth-subtractive/test_hostile_inputs", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
