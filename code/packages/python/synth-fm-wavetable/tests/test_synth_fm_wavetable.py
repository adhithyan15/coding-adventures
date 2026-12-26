"""Core unit tests for ``synth_fm_wavetable`` (SYN02)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from synth_fm_wavetable import (
    MAX_DX7_ALGORITHMS,
    NUM_OPERATORS,
    CustomFmRouting,
    EnvelopeStage,
    FmOperatorConfig,
    FmPatchConfig,
    FmRouting,
    FmVoice,
    FmWavetableSynth,
    FreqMode,
    Lfo,
    LfoConfig,
    LfoWaveform,
    OperatorEnvelope,
    OperatorEnvelopeConfig,
    SampleInterpolation,
    StealPolicy,
    SynthConfig,
    VoiceAllocator,
    WavetableBank,
    WavetableConfig,
    WavetableVoiceState,
    convex_mix,
    default_frame_len,
    dx7_topology,
    flush_coeff,
    flush_denormal,
    midi_note_to_hz,
    safe_tanh,
)
from synth_fm_wavetable.error import validate_finite, validate_strict_int


def _dft_bin_magnitude(
    samples: list[float], sample_rate: float, target_hz: float
) -> float:
    n = float(len(samples))
    re = 0.0
    im = 0.0
    for i, s in enumerate(samples):
        angle = math.tau * target_hz * float(i) / sample_rate
        re += s * math.cos(angle)
        im -= s * math.sin(angle)
    return math.hypot(re, im) / n


def test_all_32_dx7_algorithms_render_finite_non_silent_audio() -> None:
    sr = 48_000.0
    for alg in range(1, MAX_DX7_ALGORITHMS + 1):
        topo = dx7_topology(alg)
        assert topo.carrier_count >= 1
        patch = FmPatchConfig(routing=FmRouting.Dx7(alg))
        for op in patch.operators:
            op.level = 0.8
            op.mod_index = 2.0
            op.envelope = OperatorEnvelopeConfig.adsr(0.001, 0.1, 0.8, 0.1)
        voice = FmVoice(sr, patch)
        voice.note_on(60, patch)
        peak = 0.0
        for _ in range(512):
            s = voice.process_sample(440.0, 0.9, 1.0, patch)
            assert math.isfinite(s)
            assert abs(s) <= 1.0 + 1.0e-12
            if abs(s) > peak:
                peak = abs(s)
        assert peak > 0.05, f"alg {alg} produced near-silent output: {peak}"


def test_dx7_feedback_two_sample_average_prevents_nyquist_hunting() -> None:
    sr = 48_000.0
    patch = FmPatchConfig(routing=FmRouting.Dx7(32), feedback=1.0)
    for op in patch.operators:
        op.level = 0.0
    patch.operators[5].level = 1.0
    patch.operators[5].freq_mode = FreqMode.Ratio(1.0)
    patch.operators[5].envelope = OperatorEnvelopeConfig.adsr(0.0, 0.0, 1.0, 0.05)

    voice = FmVoice(sr, patch)
    voice.note_on(69, patch)
    buf: list[float] = []
    for _ in range(2048):
        s = voice.process_sample(440.0, 1.0, 1.0, patch)
        assert math.isfinite(s)
        buf.append(s)

    nyq_mag = _dft_bin_magnitude(buf[512:], sr, sr * 0.5)
    fund_mag = _dft_bin_magnitude(buf[512:], sr, 440.0)
    assert fund_mag > 0.05
    assert nyq_mag < 0.01 * fund_mag


def test_custom_6x6_fm_matrix_modulates_carrier_and_remains_bounded() -> None:
    sr = 48_000.0
    matrix = [[0.0] * NUM_OPERATORS for _ in range(NUM_OPERATORS)]
    matrix[0][1] = 4.0  # OP2 -> OP1
    matrix[1][0] = 0.5  # back-edge OP1 -> OP2 (1-sample delayed)
    patch = FmPatchConfig(
        routing=FmRouting.Custom(
            CustomFmRouting(
                matrix=matrix,
                carrier_weights=[1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                feedback=[0.0, 0.6, 0.0, 0.0, 0.0, 0.0],
            )
        ),
        feedback=0.0,
        operators=[FmOperatorConfig() for _ in range(NUM_OPERATORS)],
    )
    patch.operators[0].envelope = OperatorEnvelopeConfig.adsr(0.0, 0.0, 1.0, 0.1)
    patch.operators[1].freq_mode = FreqMode.Ratio(2.0)
    patch.operators[1].envelope = OperatorEnvelopeConfig.adsr(0.0, 0.0, 1.0, 0.1)

    voice = FmVoice(sr, patch)
    voice.note_on(60, patch)
    assert voice.carrier_envelope_level(patch) >= 0.0
    buf: list[float] = []
    for _ in range(1024):
        s = voice.process_sample(440.0, 1.0, 1.0, patch)
        assert math.isfinite(s) and abs(s) <= 1.0
        buf.append(s)
    assert voice.carrier_envelope_level(patch) > 0.5
    sideband_energy = _dft_bin_magnitude(buf, sr, 440.0 + 880.0)
    assert sideband_energy > 0.05


def test_wavetable_mipmap_eliminates_aliasing_above_nyquist() -> None:
    sr = 48_000.0
    bank = WavetableBank.basic_shapes(2048)
    assert default_frame_len() == 2048
    assert bank.num_frames() == 4
    assert bank.frame_len() == 2048
    assert bank.num_levels() == 11
    assert bank.level_max_harmonic(0) == 1024
    assert bank.level_max_harmonic(99) is None
    assert math.isfinite(bank.read_mip_sample(0, 0, 0))

    cfg = WavetableConfig(
        wt_pos=2.0 / 3.0,
        interpolation=SampleInterpolation.CUBIC_HERMITE,
        unison_voices=1,
    )
    wt = WavetableVoiceState(sr)
    wt.note_on(1)

    n = 2400
    buf: list[float] = []
    for _ in range(n):
        l_val, r_val = wt.process_sample(bank, cfg, 10_000.0, 0.0)
        assert math.isfinite(l_val) and math.isfinite(r_val)
        buf.append(l_val)

    fund = _dft_bin_magnitude(buf, sr, 10_000.0)
    alias_8k = _dft_bin_magnitude(buf, sr, 8_000.0)
    alias_18k = _dft_bin_magnitude(buf, sr, 18_000.0)
    assert fund > 0.15
    assert alias_8k < 1.0e-5 and alias_18k < 1.0e-5


def test_wavetable_presets_linear_interp_and_unison_spread() -> None:
    sr = 48_000.0
    pwm = WavetableBank.pwm_sweep(16, 1024)
    harm = WavetableBank.harmonic_morph(4, 256)
    assert harm.num_frames() == 4
    assert harm.frame_len() == 256

    cfg = WavetableConfig(
        wt_pos=0.4,
        interpolation=SampleInterpolation.LINEAR,
        unison_voices=8,
        unison_detune_cents=35.0,
        stereo_spread=1.0,
        phase_distortion=0.65,
        wavefold_drive=6.0,
        wavefold_mix=0.8,
        spectral_tilt=0.3,
    )
    wt = WavetableVoiceState(sr)
    wt.note_on(cfg.unison_voices)

    diff_lr = 0.0
    for _ in range(1024):
        l_val, r_val = wt.process_sample(pwm, cfg, 220.0, 0.0)
        assert math.isfinite(l_val) and math.isfinite(r_val)
        assert abs(l_val) <= 2.0 and abs(r_val) <= 2.0
        diff_lr += abs(l_val - r_val)
    assert diff_lr > 1.0

    # Above Nyquist emits 0.0
    assert (
        pwm.sample_bandlimited(0.0, 0.0, sr * 0.5, sr, SampleInterpolation.LINEAR)
        == 0.0
    )


def test_five_stage_envelope_and_lfo_waveforms() -> None:
    sr = 10_000.0
    cfg = OperatorEnvelopeConfig(
        delay_seconds=0.005,
        attack_seconds=0.01,
        decay1_seconds=0.01,
        break_level=0.5,
        decay2_seconds=0.01,
        sustain_level=0.25,
        release_seconds=0.01,
    )
    env = OperatorEnvelope(sr, cfg)
    env.trigger(60, 0.0)
    assert env.stage() == EnvelopeStage.DELAY

    seen: set[EnvelopeStage] = set()
    for _ in range(500):
        v = env.next_sample()
        assert math.isfinite(v) and 0.0 <= v <= 1.0
        seen.add(env.stage())
    assert {
        EnvelopeStage.ATTACK,
        EnvelopeStage.DECAY1,
        EnvelopeStage.DECAY2,
        EnvelopeStage.SUSTAIN,
    }.issubset(seen)

    env.release()
    assert env.stage() == EnvelopeStage.RELEASE
    for _ in range(200):
        env.next_sample()
    assert env.stage() == EnvelopeStage.IDLE
    assert env.current_level() == 0.0

    env.set_sample_rate(48_000.0)
    env.reset()
    assert not env.is_active()

    for wf in LfoWaveform:
        lfo = Lfo(48_000.0, LfoConfig(waveform=wf, rate_hz=100.0, initial_phase=0.1))
        vals = [lfo.next_sample() for _ in range(512)]
        assert all(-1.0 <= x <= 1.0 and math.isfinite(x) for x in vals)
        lfo.set_sample_rate(44_100.0)
        lfo.set_config(LfoConfig(waveform=wf, rate_hz=50.0, initial_phase=0.0))
        lfo.trigger()
        assert math.isfinite(lfo.next_sample())


def test_hybrid_synth_polyphonic_lifecycle_and_stealing() -> None:
    cfg = SynthConfig(max_voices=8)
    synth = FmWavetableSynth(48_000.0, cfg)
    assert synth.sample_rate_hz() == 48_000.0
    assert synth.config().max_voices == 8
    assert synth.wavetable_bank().num_frames() == 4

    synth.note_on(0, 60, 0.8)
    synth.note_on(0, 64, 0.8)
    synth.note_on(0, 67, 0.8)
    assert synth.active_voice_count() == 3

    left = [0.0] * 512
    right = [0.0] * 512
    synth.render_block(left, right)
    energy = sum(x * x for x in left) + sum(x * x for x in right)
    assert energy > 1.0

    synth.note_off(0, 60)
    synth.note_off(0, 64)
    synth.note_off(0, 67)
    for _ in range(100):
        synth.render_block(left, right)
    assert synth.active_voice_count() == 0

    # Test with_wavetable, set_wavetable_bank, set_config, reset, and steal policies
    bank = WavetableBank.pwm_sweep(4, 128)
    synth2 = FmWavetableSynth.with_wavetable(48_000.0, SynthConfig(max_voices=2), bank)
    synth2.set_wavetable_bank(WavetableBank.basic_shapes(128))
    new_cfg = SynthConfig(
        max_voices=2, steal_policy=StealPolicy.LOWEST, soft_clip=False
    )
    synth2.set_config(new_cfg)
    synth2.note_on(0, 60, 0.9)
    synth2.note_on(0, 72, 0.9)
    synth2.note_on(0, 48, 0.9)  # steals lowest (60)
    notes = sorted(s.note for s in synth2.voice_slots())
    assert notes == [48, 72]

    alloc_hi = VoiceAllocator(2, StealPolicy.HIGHEST)
    alloc_hi.allocate(0, 48, 0.9)
    alloc_hi.allocate(0, 72, 0.9)
    alloc_hi.allocate(0, 60, 0.9)  # steals highest (72)
    assert sorted(s.note for s in alloc_hi.slots()) == [48, 60]

    # Prefer releasing slot when stealing
    alloc_rel = VoiceAllocator(2, StealPolicy.OLDEST)
    alloc_rel.allocate(0, 60, 0.9)
    alloc_rel.allocate(0, 64, 0.9)
    alloc_rel.release_note(0, 64)
    outcome = alloc_rel.allocate(0, 67, 0.9)
    assert outcome.stolen and outcome.slot == 1

    # Retrigger same (channel, note) does not mark stolen
    retrig = alloc_rel.allocate(0, 60, 0.7)
    assert not retrig.stolen and retrig.slot == 0

    synth2.set_pitch_bend(0, 2.0)
    synth2.set_channel_aftertouch(0, 0.5)
    synth2.set_note_aftertouch(0, 48, 0.7)
    synth2.set_cc74(0, 0.8)
    synth2.render_block([0.0] * 16, [0.0] * 16)
    synth2.reset()
    assert synth2.active_voice_count() == 0


def test_error_utility_helpers() -> None:
    assert midi_note_to_hz(69, 0.0) == 440.0
    assert midi_note_to_hz(69, float("nan")) == 440.0
    assert safe_tanh(25.0) == 1.0
    assert safe_tanh(-25.0) == -1.0
    assert safe_tanh(float("nan")) == 0.0
    assert safe_tanh(float("inf")) == 1.0
    assert safe_tanh(float("-inf")) == -1.0
    assert convex_mix(0.0, 1.0, 0.5) == 0.5
    assert flush_denormal(1.0e-35) == 0.0
    assert flush_denormal(-0.0) == 0.0
    assert flush_coeff(-1.0) == 0.0
    assert validate_finite("x", 1.5) == 1.5
    assert validate_strict_int("n", 7) == 7


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "synth-fm-wavetable/test_synth_fm_wavetable", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
