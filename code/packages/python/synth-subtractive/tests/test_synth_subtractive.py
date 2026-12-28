"""Unit tests for ``synth_subtractive`` (`SYN01`)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from synth_subtractive import (
    SUBNORMAL_THRESHOLD,
    AdsrConfig,
    AdsrEnvelope,
    AdsrStage,
    FilterKind,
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
    VoiceAllocator,
    ZdfSvfConfig,
    ZdfSvfFilter,
)


def test_polyblep_waveforms_and_pwm_duty() -> None:
    sr = 48_000.0
    for wf in OscWaveform:
        osc = PolyBlepOscillator(
            sr, PolyBlepOscConfig(waveform=wf, freq_hz=440.0)
        )
        buf = [0.0] * 1024
        osc.process_block(buf)
        assert all(math.isfinite(s) and abs(s) <= 1.25 for s in buf)
        assert any(abs(s) > 0.1 for s in buf)

    sq_low = PolyBlepOscillator(
        sr,
        PolyBlepOscConfig(waveform=OscWaveform.SQUARE, freq_hz=200.0, duty_cycle=0.2),
    )
    sq_high = PolyBlepOscillator(
        sr,
        PolyBlepOscConfig(waveform=OscWaveform.SQUARE, freq_hz=200.0, duty_cycle=0.8),
    )
    b_low = [0.0] * 2400
    b_high = [0.0] * 2400
    sq_low.process_block(b_low)
    sq_high.process_block(b_high)
    assert sum(b_low) / 2400.0 < -0.4
    assert sum(b_high) / 2400.0 > 0.4


def test_unison_stereo_spread_and_setters() -> None:
    osc = PolyBlepOscillator(
        48_000.0,
        PolyBlepOscConfig(
            waveform=OscWaveform.SAW,
            freq_hz=220.0,
            unison_voices=8,
            detune_cents=35.0,
            stereo_spread=1.0,
        ),
    )
    assert osc.sample_rate_hz() == 48_000.0
    assert osc.config().unison_voices == 8
    left = [0.0] * 512
    right = [0.0] * 512
    osc.render_stereo_block(left, right)
    diff_energy = sum((a - b) * (a - b) for a, b in zip(left, right, strict=True))
    assert diff_energy > 0.1

    osc.set_frequency(330.0)
    osc.set_duty_cycle(0.3)
    osc.set_waveform(OscWaveform.SQUARE)
    osc.set_unison(1, 0.0, 0.0)
    assert osc.config().unison_voices == 1
    assert osc.config().waveform is OscWaveform.SQUARE
    assert math.isfinite(osc.next_sample())


def test_svf_and_ladder_modes_and_passive_decay() -> None:
    sr = 48_000.0
    for mode in FilterMode:
        svf = ZdfSvfFilter(
            sr,
            ZdfSvfConfig(mode=mode, cutoff_hz=1200.0, resonance=0.9, drive=2.0),
        )
        ladder = LadderFilter(
            sr,
            LadderFilterConfig(mode=mode, cutoff_hz=1200.0, resonance=0.9, drive=2.0),
        )
        assert svf.sample_rate_hz() == sr
        assert ladder.sample_rate_hz() == sr
        assert svf.config().mode is mode
        assert ladder.config().mode is mode
        assert svf.g_coeff() >= SUBNORMAL_THRESHOLD
        assert ladder.g_coeff() >= SUBNORMAL_THRESHOLD

        exc = [0.0] * 256
        exc[0] = 1.0
        out_svf = [0.0] * 256
        out_lad = [0.0] * 256
        svf.process_block(exc, out_svf)
        ladder.process_block(exc, out_lad)
        assert all(math.isfinite(s) for s in out_svf)
        assert all(math.isfinite(s) for s in out_lad)

        prev_e = svf.total_energy_sq()
        for _ in range(128):
            _ = svf.process_sample(0.0)
            e = svf.total_energy_sq()
            assert e <= prev_e + 1.0e-15
            prev_e = e

        svf.set_params(800.0, 0.5, 1.5)
        svf.set_mode(FilterMode.NOTCH)
        svf.process_block_in_place(out_svf)
        svf.reset()
        assert svf.total_energy_sq() == 0.0

        ladder.set_params(800.0, 0.5, 1.5)
        ladder.set_cutoff(900.0)
        ladder.set_mode(FilterMode.BANDPASS)
        ladder.process_block_in_place(out_lad)
        ladder.reset()
        assert ladder.total_energy_sq() == 0.0


def test_adsr_and_lfo_lifecycle() -> None:
    sr = 1000.0
    env = AdsrEnvelope(
        sr,
        AdsrConfig(
            attack_seconds=0.01,
            decay_seconds=0.02,
            sustain_level=0.5,
            release_seconds=0.02,
        ),
    )
    assert env.is_idle()
    assert env.next_sample() == 0.0
    env.release()
    assert env.is_idle()

    env.trigger(True)
    assert env.stage() is AdsrStage.ATTACK
    for _ in range(15):
        _ = env.next_sample()
    assert env.stage() in (AdsrStage.DECAY, AdsrStage.SUSTAIN)
    for _ in range(60):
        _ = env.next_sample()
    assert env.stage() is AdsrStage.SUSTAIN

    env.release()
    assert env.stage() is AdsrStage.RELEASE
    for _ in range(100):
        _ = env.next_sample()
    assert env.is_idle()

    env.set_config(
        AdsrConfig(
            attack_seconds=0.0,
            decay_seconds=0.01,
            sustain_level=0.4,
            release_seconds=0.01,
        )
    )
    env.trigger(False)
    env.reset()
    assert env.level() == 0.0

    for wf in LfoWaveform:
        lfo = Lfo(sr, LfoConfig(waveform=wf, rate_hz=50.0, bipolar=True, seed=123))
        vals = [lfo.next_sample() for _ in range(40)]
        assert all(-1.0 <= v <= 1.0 for v in vals)
        lfo.set_config(LfoConfig(waveform=wf, rate_hz=10.0, bipolar=False, seed=456))
        lfo.reset()
        uvals = [lfo.next_sample() for _ in range(20)]
        assert all(0.0 <= v <= 1.0 for v in uvals)


def test_voice_allocator_steal_policies() -> None:
    alloc = VoiceAllocator(2, StealPolicy.OLDEST)
    assert alloc.max_voices() == 2
    assert alloc.steal_policy() is StealPolicy.OLDEST
    assert alloc.allocate(0, 60, 0.8) == (0, False)
    assert alloc.allocate(0, 64, 0.8) == (1, False)
    # Re-trigger same held (channel, note) reuses slot without steal
    assert alloc.allocate(0, 60, 0.9) == (0, False)
    assert alloc.allocate(0, 67, 0.8) == (1, True)

    q_alloc = VoiceAllocator(2, StealPolicy.QUIETEST)
    q_alloc.allocate(0, 60, 0.8)
    q_alloc.allocate(0, 64, 0.8)
    q_alloc.set_amp_level(0, 0.9)
    q_alloc.set_amp_level(1, 0.1)
    assert q_alloc.allocate(0, 67, 0.8) == (1, True)

    l_alloc = VoiceAllocator(2, StealPolicy.LOWEST)
    l_alloc.allocate(0, 72, 0.8)
    l_alloc.allocate(0, 55, 0.8)
    assert l_alloc.allocate(0, 60, 0.8) == (1, True)

    h_alloc = VoiceAllocator(2, StealPolicy.HIGHEST)
    h_alloc.allocate(0, 72, 0.8)
    h_alloc.allocate(0, 55, 0.8)
    assert h_alloc.allocate(0, 60, 0.8) == (0, True)
    h_alloc.set_steal_policy(StealPolicy.OLDEST)
    assert h_alloc.steal_policy() is StealPolicy.OLDEST
    h_alloc.reset()
    assert h_alloc.active_count() == 0


def test_subtractive_synth_mpe_svf_and_release_to_idle() -> None:
    for kind in (FilterKind.ZDF_SVF, FilterKind.LADDER):
        synth = SubtractiveSynth(
            48_000.0,
            SubtractiveSynthConfig(
                max_voices=4,
                filter_kind=kind,
                amp_adsr=AdsrConfig(
                    attack_seconds=0.0,
                    decay_seconds=0.01,
                    sustain_level=0.8,
                    release_seconds=0.005,
                ),
            ),
        )
        assert synth.sample_rate_hz() == 48_000.0
        assert synth.config().filter_kind is kind
        synth.note_on(0, 60, 0.9)
        synth.set_pitch_bend(0, 12.0)
        synth.set_cc74(0, 0.75)
        synth.set_aftertouch(0, 0.5)
        assert synth.active_voices() == 1

        left = [0.0] * 256
        right = [0.0] * 256
        synth.render_block(left, right)
        assert any(abs(x) > 1.0e-3 for x in left)
        assert all(math.isfinite(x) for x in left + right)

        synth.note_off(0, 60)
        for _ in range(20):
            synth.render_block(left, right)
        assert synth.active_voices() == 0

        synth.note_on(0, 62, 0.8)
        synth.all_notes_off()
        assert not synth.voice_slots()[0].held
        synth.reset()
        assert synth.active_voices() == 0


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "synth-subtractive/test_synth_subtractive", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
