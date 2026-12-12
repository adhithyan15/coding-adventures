"""Unit and Rust-parity tests for ``daw_envelope_lfo`` (`DAW01`)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_envelope_lfo import (
    CurveShape,
    DahdsrConfig,
    DahdsrEnvelope,
    DahdsrStage,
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
    shape_unit,
)


def test_dahdsr_full_stage_progression_sample_accurate() -> None:
    cfg = DahdsrConfig(
        delay_seconds=0.2,
        attack_seconds=0.4,
        hold_seconds=0.2,
        decay_seconds=0.4,
        sustain_level=0.5,
        release_seconds=0.4,
        attack_curve=CurveShape.LINEAR,
        decay_curve=CurveShape.LINEAR,
        release_curve=CurveShape.LINEAR,
        trigger_mode=TriggerMode.RETRIGGER,
    )
    env = DahdsrEnvelope(10.0, cfg)
    assert env.sample_rate_hz() == 10.0
    assert env.stage() is DahdsrStage.IDLE
    assert env.next_sample() == 0.0

    env.note_on()
    assert env.stage() is DahdsrStage.DELAY
    assert env.next_sample() == 0.0
    assert env.next_sample() == 0.0
    assert env.stage() is DahdsrStage.ATTACK

    assert math.isclose(env.next_sample(), 0.25, abs_tol=1e-12)
    assert math.isclose(env.next_sample(), 0.50, abs_tol=1e-12)
    assert math.isclose(env.next_sample(), 0.75, abs_tol=1e-12)
    assert math.isclose(env.next_sample(), 1.00, abs_tol=1e-12)
    assert env.stage() is DahdsrStage.HOLD

    assert env.next_sample() == 1.0
    assert env.next_sample() == 1.0
    assert env.stage() is DahdsrStage.DECAY

    assert math.isclose(env.next_sample(), 0.875, abs_tol=1e-12)
    assert math.isclose(env.next_sample(), 0.750, abs_tol=1e-12)
    assert math.isclose(env.next_sample(), 0.625, abs_tol=1e-12)
    assert math.isclose(env.next_sample(), 0.500, abs_tol=1e-12)
    assert env.stage() is DahdsrStage.SUSTAIN
    assert env.next_sample() == 0.5

    env.note_off()
    assert env.stage() is DahdsrStage.RELEASE
    assert math.isclose(env.next_sample(), 0.375, abs_tol=1e-12)
    assert math.isclose(env.next_sample(), 0.250, abs_tol=1e-12)
    assert math.isclose(env.next_sample(), 0.125, abs_tol=1e-12)
    assert env.next_sample() == 0.0
    assert env.stage() is DahdsrStage.IDLE

    env.note_on()
    env.reset()
    assert env.stage() is DahdsrStage.IDLE
    assert env.level() == 0.0


def test_dahdsr_trigger_modes_and_reconfig() -> None:
    base = DahdsrConfig(
        delay_seconds=0.0,
        attack_seconds=0.4,
        hold_seconds=0.0,
        decay_seconds=0.2,
        sustain_level=0.6,
        release_seconds=0.4,
    )
    r = DahdsrEnvelope(10.0, base)
    r.note_on()
    r.next_sample()
    r.next_sample()
    assert math.isclose(r.level(), 0.5, abs_tol=1e-12)
    r.note_on()
    assert r.level() == 0.0

    legato_cfg = DahdsrConfig(
        delay_seconds=0.0,
        attack_seconds=0.4,
        hold_seconds=0.0,
        decay_seconds=0.2,
        sustain_level=0.6,
        release_seconds=0.4,
        trigger_mode=TriggerMode.LEGATO,
    )
    legato = DahdsrEnvelope(10.0, legato_cfg)
    legato.note_on()
    legato.next_sample()
    legato.next_sample()
    assert math.isclose(legato.level(), 0.5, abs_tol=1e-12)
    legato.note_on()
    assert math.isclose(legato.level(), 0.5, abs_tol=1e-12)
    assert math.isclose(legato.next_sample(), 0.75, abs_tol=1e-12)
    legato.note_off()
    rel1 = legato.next_sample()
    assert rel1 < 0.75
    legato.note_on()
    assert legato.stage() is DahdsrStage.ATTACK
    assert legato.next_sample() > rel1

    steal = DahdsrEnvelope(
        10.0,
        DahdsrConfig(
            delay_seconds=0.0,
            attack_seconds=0.4,
            hold_seconds=0.0,
            decay_seconds=0.2,
            sustain_level=0.6,
            release_seconds=0.4,
            trigger_mode=TriggerMode.STEAL,
        ),
    )
    steal.note_on()
    steal.next_sample()
    steal.next_sample()
    steal.note_on()
    after_steal = steal.next_sample()
    assert 0.5 < after_steal < 1.0

    steal.set_config(base)
    steal.set_sample_rate(20.0)
    assert steal.sample_rate_hz() == 20.0


def test_dahdsr_zero_durations_and_curves() -> None:
    env = DahdsrEnvelope(
        48_000.0,
        DahdsrConfig(
            delay_seconds=0.0,
            attack_seconds=0.0,
            hold_seconds=0.0,
            decay_seconds=0.0,
            sustain_level=0.4,
            release_seconds=0.0,
        ),
    )
    env.note_on()
    assert env.stage() is DahdsrStage.SUSTAIN
    assert env.next_sample() == 0.4
    env.note_off()
    assert env.stage() is DahdsrStage.IDLE
    assert env.next_sample() == 0.0

    exp_mid = shape_unit(0.5, CurveShape.EXPONENTIAL)
    lin_mid = shape_unit(0.5, CurveShape.LINEAR)
    log_mid = shape_unit(0.5, CurveShape.LOGARITHMIC)
    assert exp_mid < lin_mid < log_mid
    assert shape_unit(0.0, CurveShape.EXPONENTIAL) == 0.0
    assert shape_unit(1.0, CurveShape.EXPONENTIAL) == 1.0
    assert shape_unit(0.0, CurveShape.LOGARITHMIC) == 0.0
    assert shape_unit(1.0, CurveShape.LOGARITHMIC) == 1.0


def test_mseg_sustain_loop_and_release() -> None:
    cfg = MsegConfig(
        points=[
            MsegPoint(0.0, 0.0, CurveShape.LINEAR),
            MsegPoint(0.2, 1.0, CurveShape.LINEAR),
            MsegPoint(0.4, 0.5, CurveShape.LINEAR),
            MsegPoint(0.6, 0.0, CurveShape.LINEAR),
        ],
        sustain_index=2,
        loop_range=(1, 2),
    )
    mseg = MsegEnvelope(10.0, cfg)
    assert mseg.sample_rate_hz() == 10.0
    mseg.note_on()
    assert mseg.is_active()
    assert math.isclose(mseg.next_sample(), 0.5, abs_tol=1e-12)
    assert math.isclose(mseg.next_sample(), 1.0, abs_tol=1e-12)
    assert math.isclose(mseg.next_sample(), 0.75, abs_tol=1e-12)
    assert math.isclose(mseg.next_sample(), 0.5, abs_tol=1e-12)
    assert math.isclose(mseg.level(), 0.5, abs_tol=1e-12)
    assert math.isclose(mseg.next_sample(), 0.75, abs_tol=1e-12)
    assert math.isclose(mseg.next_sample(), 0.5, abs_tol=1e-12)

    mseg.note_off()
    block = [0.0] * 6
    mseg.process_block(block)
    assert not mseg.is_active()
    assert mseg.level() == 0.0
    assert mseg.next_sample() == 0.0

    mseg.note_on()
    mseg.reset()
    assert not mseg.is_active()
    assert mseg.level() == 0.0


def test_mseg_early_loop_and_sustain_hold() -> None:
    early = MsegEnvelope(
        10.0,
        MsegConfig(
            points=[
                MsegPoint(0.0, 0.0, CurveShape.LINEAR),
                MsegPoint(0.4, 1.0, CurveShape.LINEAR),
                MsegPoint(0.8, 0.0, CurveShape.LINEAR),
            ],
            sustain_index=1,
            loop_range=None,
        ),
    )
    early.note_on()
    assert math.isclose(early.next_sample(), 0.25, abs_tol=1e-12)
    early.note_off()
    early.note_off()
    assert math.isclose(early.next_sample(), 0.50, abs_tol=1e-12)
    assert math.isclose(early.next_sample(), 0.75, abs_tol=1e-12)
    assert math.isclose(early.next_sample(), 1.00, abs_tol=1e-12)
    assert math.isclose(early.next_sample(), 0.75, abs_tol=1e-12)
    assert math.isclose(early.next_sample(), 0.50, abs_tol=1e-12)
    assert math.isclose(early.next_sample(), 0.25, abs_tol=1e-12)
    assert early.next_sample() == 0.0
    assert not early.is_active()

    hold = MsegEnvelope(
        10.0,
        MsegConfig(
            points=[
                MsegPoint(0.0, 0.0, CurveShape.LINEAR),
                MsegPoint(0.2, 0.8, CurveShape.LINEAR),
                MsegPoint(0.4, 0.0, CurveShape.LINEAR),
            ],
            sustain_index=1,
            loop_range=None,
        ),
    )
    hold.note_on()
    assert math.isclose(hold.next_sample(), 0.4, abs_tol=1e-12)
    assert math.isclose(hold.next_sample(), 0.8, abs_tol=1e-12)
    assert math.isclose(hold.next_sample(), 0.8, abs_tol=1e-12)
    hold.note_off()
    assert math.isclose(hold.next_sample(), 0.4, abs_tol=1e-12)
    assert hold.next_sample() == 0.0
    assert not hold.is_active()

    # Sustain at final point terminates cleanly on note_off
    end_sustain = MsegEnvelope(
        10.0,
        MsegConfig(
            points=[
                MsegPoint(0.0, 0.0, CurveShape.LINEAR),
                MsegPoint(0.2, 0.9, CurveShape.LINEAR),
            ],
            sustain_index=1,
            loop_range=None,
        ),
    )
    end_sustain.note_on()
    end_sustain.next_sample()
    end_sustain.next_sample()
    end_sustain.note_off()
    assert not end_sustain.is_active()


def test_lfo_waveforms_tempo_sync_and_reset() -> None:
    lfo = LfoEngine(
        100.0,
        LfoConfig(
            waveform=LfoWaveform.SAMPLE_AND_HOLD,
            rate=LfoRateTempoSync(bpm=120.0, division=TempoDivision.QUARTER),
            phase_offset=0.25,
            polarity=LfoPolarity.UNIPOLAR,
            seed=42,
        ),
    )
    assert math.isclose(lfo.frequency_hz(), 2.0, abs_tol=1e-12)
    assert math.isclose(lfo.phase(), 0.25, abs_tol=1e-12)

    run1 = [0.0] * 120
    lfo.process_block(run1)
    assert all(0.0 <= v <= 1.0 for v in run1)

    lfo.reset_phase()
    run2 = [0.0] * 120
    lfo.process_block(run2)
    assert run1 == run2

    lfo.set_rate(LfoRateHz(4.0))
    assert math.isclose(lfo.frequency_hz(), 4.0, abs_tol=1e-12)
    lfo.set_sample_rate(200.0)
    assert math.isclose(lfo.frequency_hz(), 4.0, abs_tol=1e-12)

    for div in TempoDivision:
        assert div.beats_per_cycle() > 0.0

    for wf in (
        LfoWaveform.SINE,
        LfoWaveform.TRIANGLE,
        LfoWaveform.SAW_UP,
        LfoWaveform.SAW_DOWN,
        LfoWaveform.SQUARE,
    ):
        w = LfoEngine(
            48_000.0,
            LfoConfig(
                waveform=wf,
                rate=LfoRateHz(5.0),
                phase_offset=0.0,
                polarity=LfoPolarity.BIPOLAR,
                seed=1,
            ),
        )
        buf = [0.0] * 512
        w.process_block(buf)
        assert all(-1.0 <= v <= 1.0 for v in buf)


def test_smoothers_converge_and_retime() -> None:
    op = OnePoleSmoother(1000.0, 0.01, 0.0)
    op.set_target(1.0)
    assert op.target() == 1.0
    prev = 0.0
    for _ in range(200):
        v = op.next_sample()
        assert prev <= v <= 1.0
        prev = v
    assert prev > 0.99

    op.set_time(0.0)
    assert op.is_settled()
    op.reset(1e-35)
    assert op.current() == 0.0
    assert math.copysign(1.0, op.current()) == 1.0

    lr = LinearRampSmoother(10.0, 1.0, 0.0)
    lr.set_target(1.0)
    assert lr.target() == 1.0
    assert math.isclose(lr.next_sample(), 0.1, abs_tol=1e-12)
    assert math.isclose(lr.next_sample(), 0.2, abs_tol=1e-12)
    lr.set_time(0.4)
    assert math.isclose(lr.next_sample(), 0.4, abs_tol=1e-12)
    assert math.isclose(lr.next_sample(), 0.6, abs_tol=1e-12)
    assert math.isclose(lr.next_sample(), 0.8, abs_tol=1e-12)
    assert math.isclose(lr.next_sample(), 1.0, abs_tol=1e-12)
    assert lr.is_settled()

    lr.set_time(0.0)
    assert lr.is_settled()
    lr.reset(0.25)
    assert lr.current() == 0.25


def test_matrix_dag_propagation_and_clear() -> None:
    mat = ModulationMatrix(4)
    assert mat.node_count() == 4
    mat.add_route(ModRoute(source=0, target=1, depth=2.0, bipolar=True))
    mat.add_route(ModRoute(source=1, target=3, depth=0.5, bipolar=False))
    mat.add_route(ModRoute(source=2, target=3, depth=-0.5, bipolar=True))
    assert len(mat.routes()) == 3
    assert len(mat.topological_order()) == 4

    out = [0.0] * 4
    mat.evaluate([0.6, 0.2, -0.4, 0.1], out)
    assert math.isclose(out[0], 0.6, abs_tol=1e-12)
    assert math.isclose(out[1], 0.8, abs_tol=1e-12)
    assert math.isclose(out[2], -0.4, abs_tol=1e-12)
    assert math.isclose(out[3], 0.7, abs_tol=1e-12)

    mat.clear()
    assert mat.routes() == []
    assert mat.topological_order() == [0, 1, 2, 3]

def register_tests(suite: Suite) -> None:
    """Register all daw_envelope_lfo tests into ``suite``."""
    register_module_tests(suite, "daw_envelope_lfo", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
