"""Dedicated hostile-input security test suite for ``synth_fm_wavetable`` (SYN02).

Covers:
- CWE-20 (Input / Config / MIDI / Algorithm / Type validation)
- CWE-190 / CWE-369 / CWE-681 (Overflow, Div-by-Zero, NaN/Inf, huge ints,
  IEEE-754 subnormals, pre-FTZ bounds checking, envelope lockup)
- CWE-400 / CWE-674 / CWE-835 (Resource caps, DoS bounds, 64-voice stress)
- Transactional atomicity, buffer aliasing, defensive copying, MPE isolation.
"""

from __future__ import annotations

import math
from collections import deque

from coding_adventures_test_bootstrap import (
    Suite,
    raises,
    register_namespace,
    run_main,
)

from synth_fm_wavetable import (
    I64_MAX,
    I64_MIN,
    MAX_BLOCK_SAMPLES,
    MAX_FRAME_LEN,
    MAX_FRAMES,
    MAX_UNISON,
    MAX_VOICES,
    MAX_WAVETABLE_SAMPLE,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    CustomFmRouting,
    EnvelopeStage,
    FmOperatorConfig,
    FmOperatorState,
    FmPatchConfig,
    FmRouting,
    FmVoice,
    FmWavetableSynth,
    FreqMode,
    LfoConfig,
    OperatorEnvelope,
    OperatorEnvelopeConfig,
    SampleInterpolation,
    SplitMix64,
    StealPolicy,
    SynthConfig,
    SynthError,
    VoiceAllocator,
    WavetableBank,
    WavetableConfig,
    WavetableVoiceState,
    apply_wavefolder,
    convex_mix,
    fft_radix2,
    midi_note_to_hz,
    warp_phase_distortion,
    warrant_clamp_feedback_bps,
    warrant_clamp_mod_index_bps,
    warrant_flush_denormal_scaled,
    warrant_validate_algorithm,
    warrant_validate_block_len,
    warrant_validate_midi_event,
    warrant_validate_sample_rate,
    warrant_validate_voice_count,
    warrant_validate_wavetable_dims,
)


def assert_no_hw_subnormal(x: float, ctx: str) -> None:
    """Assert finite, non-subnormal (or exact +0.0), and never -0.0."""
    assert math.isfinite(x), f"{ctx}: non-finite value {x}"
    assert x == 0.0 or abs(x) >= SUBNORMAL_THRESHOLD, (
        f"{ctx}: sub-FTZ / hardware subnormal value {x:e}"
    )
    if x == 0.0:
        assert math.copysign(1.0, x) > 0.0, f"{ctx}: negative zero -0.0 emitted"


def test_hostile_cwe_20_rejects_invalid_sample_rates_algorithms_and_configs() -> None:
    for bad_sr in [
        float("nan"),
        float("inf"),
        float("-inf"),
        0.0,
        -48_000.0,
        7_999.999,
        384_000.001,
        1.0e-300,
        True,
        False,
        1 << 1025,
        -(1 << 1025),
        "48000",
    ]:
        with raises(SynthError) as exc:
            FmWavetableSynth(bad_sr, SynthConfig())  # type: ignore[arg-type]
        assert exc.value.kind == "InvalidSampleRate"

    # Boundary valid sample rates
    assert FmWavetableSynth(8_000.0, SynthConfig()).sample_rate_hz() == 8_000.0
    assert FmWavetableSynth(384_000.0, SynthConfig()).sample_rate_hz() == 384_000.0

    for bad_alg in [0, 33, 255, -1, True, False]:
        cfg = SynthConfig()
        cfg.fm_patch.routing = FmRouting.Dx7(bad_alg)
        with raises(SynthError) as exc:
            FmWavetableSynth(48_000.0, cfg)
        assert exc.value.kind == "InvalidAlgorithm"

    bad_configs: list[SynthConfig] = []

    c1 = SynthConfig()
    c1.fm_patch.feedback = float("nan")
    bad_configs.append(c1)

    c2 = SynthConfig()
    c2.fm_patch.feedback = 1.0001
    bad_configs.append(c2)

    c3 = SynthConfig()
    c3.fm_patch.operators[0].mod_index = float("inf")
    bad_configs.append(c3)

    c4 = SynthConfig()
    c4.fm_patch.operators[2].freq_mode = FreqMode.Ratio(64.1)
    bad_configs.append(c4)

    c5 = SynthConfig()
    c5.fm_patch.operators[3].freq_mode = FreqMode.FixedHz(-1.0)
    bad_configs.append(c5)

    custom_hi = CustomFmRouting()
    custom_hi.matrix[0][1] = 16.5
    c6 = SynthConfig()
    c6.fm_patch.routing = FmRouting.Custom(custom_hi)
    bad_configs.append(c6)

    custom_nan = CustomFmRouting()
    custom_nan.matrix[2][3] = float("nan")
    c7 = SynthConfig()
    c7.fm_patch.routing = FmRouting.Custom(custom_nan)
    bad_configs.append(c7)

    c8 = SynthConfig()
    c8.wavetable.unison_voices = 0
    bad_configs.append(c8)

    c9 = SynthConfig()
    c9.wavetable.unison_voices = 9
    bad_configs.append(c9)

    c10 = SynthConfig()
    c10.wavetable.wavefold_drive = 0.5
    bad_configs.append(c10)

    c11 = SynthConfig()
    c11.wavetable.spectral_tilt = float("-inf")
    bad_configs.append(c11)

    c12 = SynthConfig(lfo=LfoConfig(rate_hz=201.0))
    bad_configs.append(c12)

    for cfg in bad_configs:
        with raises(SynthError):
            FmWavetableSynth(48_000.0, cfg)


def test_hostile_cwe_400_enforces_voice_wavetable_and_block_resource_caps() -> None:
    for bad_v in [0, MAX_VOICES + 1, 1 << 63, -1, True, False]:
        cfg = SynthConfig(max_voices=bad_v)
        with raises(SynthError) as exc:
            FmWavetableSynth(48_000.0, cfg)
        assert exc.value.kind == "InvalidVoiceCount"

    # Wavetable bank dimension caps
    with raises(SynthError):
        WavetableBank.from_frames([])
    with raises(SynthError):
        WavetableBank.from_frames([[0.0] * 64 for _ in range(MAX_FRAMES + 1)])
    with raises(SynthError):
        WavetableBank.from_frames([[0.0] * 32])
    with raises(SynthError):
        WavetableBank.from_frames([[0.0] * 1000])
    with raises(SynthError):
        WavetableBank.from_frames([[0.0] * (MAX_FRAME_LEN * 2)])
    with raises(SynthError):
        WavetableBank.from_frames([[0.0] * 64, [0.0] * 128])
    with raises(SynthError):
        WavetableBank.from_frames([[float("nan")] * 64])
    with raises(SynthError):
        WavetableBank.from_frames([[float("inf")] * 64])
    with raises(SynthError):
        WavetableBank.from_frames([[True] * 64])  # type: ignore[list-item]
    with raises(SynthError):
        WavetableBank.from_frames([[1 << 1025] * 64])

    # Max valid wavetable: 64 frames x 4096 samples
    max_bank = WavetableBank.pwm_sweep(MAX_FRAMES, MAX_FRAME_LEN)
    assert max_bank.num_frames() == MAX_FRAMES
    assert max_bank.frame_len() == MAX_FRAME_LEN

    # Block size caps, type/aliasing guards, and transactional rollback
    synth = FmWavetableSynth(48_000.0, SynthConfig())
    synth.note_on(0, 60, 0.9)
    before_slots = synth.voice_slots()

    for bad_l, bad_r in [
        ([], []),
        ([42.0] * 16, [99.0] * 8),
        ([7.0] * (MAX_BLOCK_SAMPLES + 1), [8.0] * (MAX_BLOCK_SAMPLES + 1)),
        (deque([0.0] * 16), [0.0] * 16),
        ((0.0,) * 16, [0.0] * 16),
        (None, [0.0] * 16),
        ("abcd", [0.0] * 4),
        (b"abcd", [0.0] * 4),
        (bytearray(4), [0.0] * 4),
    ]:
        with raises(SynthError) as exc:
            synth.render_block(bad_l, bad_r)  # type: ignore[arg-type]
        assert exc.value.kind == "InvalidBlockSize"
        assert synth.voice_slots() == before_slots

    l_mis = [42.0] * 16
    r_mis = [99.0] * 8
    with raises(SynthError) as exc:
        synth.render_block(l_mis, r_mis)
    assert exc.value.kind == "InvalidBlockSize"
    assert l_mis == [42.0] * 16
    assert r_mis == [99.0] * 8

    # Aliased left is right must fail BEFORE mutating state or buffers
    aliased = [3.25] * 32
    with raises(SynthError) as exc:
        synth.render_block(aliased, aliased)
    assert exc.value.kind == "InvalidBlockSize"
    assert aliased == [3.25] * 32
    assert synth.voice_slots() == before_slots

    # Exact MAX_BLOCK_SAMPLES succeeds
    l_max = [0.0] * MAX_BLOCK_SAMPLES
    r_max = [0.0] * MAX_BLOCK_SAMPLES
    synth.render_block(l_max, r_max)


def test_hostile_pre_ftz_bounds_and_huge_int_bool_rejection() -> None:
    alloc = VoiceAllocator(4, StealPolicy.QUIETEST)

    # -5e-324 must fail [0.0, ...] bounds BEFORE FTZ flushing to +0.0!
    neg_subnormal = -5.0e-324
    with raises(SynthError) as exc:
        alloc.allocate(0, 60, neg_subnormal)
    assert exc.value.kind == "InvalidParameter"

    # +5e-324 and -0.0 pass [0.0, ...] and canonicalize to +0.0
    for ok_zero in [-0.0, 5.0e-324]:
        out = alloc.allocate(0, 60, ok_zero)
        vel = alloc.slots()[out.slot].velocity
        assert vel == 0.0 and math.copysign(1.0, vel) > 0.0

    # Envelope stages also reject -5e-324 on [0.0, 120.0]
    for bad_val in [neg_subnormal, True, False, 1 << 1025, -(1 << 1025)]:
        cfg = OperatorEnvelopeConfig(attack_seconds=bad_val)  # type: ignore[arg-type]
        with raises(SynthError):
            OperatorEnvelope(48_000.0, cfg)

    # Huge ints rejected cleanly in SplitMix64 and warrant ops
    for bad_seed in [-1, U64_MAX + 1, 1 << 2000, True, False]:
        with raises(SynthError):
            SplitMix64(bad_seed)  # type: ignore[arg-type]


def test_hostile_defensive_copying_of_mutable_list_inputs() -> None:
    frames = [[0.25] * 64, [-0.25] * 64]
    bank = WavetableBank.from_frames(frames)
    frames[0][0] = float("nan")
    frames.clear()
    assert bank.num_frames() == 2
    assert math.isfinite(bank.read_mip_sample(0, 0, 0))

    matrix = [[0.0] * 6 for _ in range(6)]
    weights = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    fb = [0.1, 0.0, 0.0, 0.0, 0.0, 0.0]
    custom = CustomFmRouting(matrix=matrix, carrier_weights=weights, feedback=fb)
    cfg = SynthConfig()
    cfg.fm_patch.routing = FmRouting.Custom(custom)
    synth = FmWavetableSynth(48_000.0, cfg)

    # Mutating caller lists/configs after construction must not affect synth
    matrix[0][1] = float("nan")
    weights[0] = float("inf")
    fb[0] = 999.0
    cfg.fm_patch.operators[0].level = float("nan")
    cfg.fm_patch.operators.clear()

    synth.note_on(0, 60, 0.9)
    l_buf = [0.0] * 32
    r_buf = [0.0] * 32
    synth.render_block(l_buf, r_buf)
    for x in l_buf + r_buf:
        assert_no_hw_subnormal(x, "defensive copy render")


def test_hostile_cwe_681_ultra_short_envelope_and_denormal_ftz_hygiene() -> None:
    for sr, atk in [
        (8_000.0, 1.0e-309),
        (48_000.0, 1.0e-314),
        (384_000.0, 1.0e-12),
        (8_000.0, 0.0),
    ]:
        cfg = OperatorEnvelopeConfig(
            delay_seconds=1.0e-310,
            attack_seconds=atk,
            decay1_seconds=1.0e-310,
            break_level=0.6,
            decay2_seconds=0.01,
            sustain_level=0.5,
            release_seconds=1.0e-310,
        )
        env = OperatorEnvelope(sr, cfg)
        env.trigger(127, 1.0)
        first = env.next_sample()
        assert first > 0.9
        assert env.stage() != EnvelopeStage.ATTACK

    cfg = SynthConfig()
    cfg.wavetable.spectral_tilt = -0.95
    cfg.amp_envelope = OperatorEnvelopeConfig.adsr(0.0, 0.005, 0.0, 0.005)
    for op in cfg.fm_patch.operators:
        op.envelope = OperatorEnvelopeConfig.adsr(0.0, 0.005, 0.0, 0.005)
    synth = FmWavetableSynth(48_000.0, cfg)
    synth.note_on(0, 60, 1.0e-25)
    l_buf = [0.0] * 256
    r_buf = [0.0] * 256
    for blk in range(20):
        synth.render_block(l_buf, r_buf)
        for i in range(256):
            assert_no_hw_subnormal(l_buf[i], f"block {blk} L[{i}]")
            assert_no_hw_subnormal(r_buf[i], f"block {blk} R[{i}]")


def test_hostile_cwe_20_midi_mpe_isolation_and_amp_level_validation() -> None:
    alloc = VoiceAllocator(4, StealPolicy.QUIETEST)

    with raises(SynthError) as exc:
        alloc.allocate(16, 60, 0.5)
    assert exc.value.kind == "OutOfRange"
    with raises(SynthError) as exc:
        alloc.allocate(0, 128, 0.5)
    assert exc.value.kind == "OutOfRange"
    for bad_vel in [float("nan"), -0.01, 1.01, True]:
        with raises(SynthError):
            alloc.allocate(0, 60, bad_vel)
    for bad_bend in [96.1, float("nan"), True]:
        with raises(SynthError):
            alloc.set_channel_pitch_bend(0, bad_bend)
    for bad_slot in [4, -1, True]:
        with raises(SynthError):
            alloc.set_amp_level(bad_slot, 0.5)
    for bad_lvl in [float("nan"), 1.5, -5.0e-324]:
        with raises(SynthError):
            alloc.set_amp_level(0, bad_lvl)

    # Cross-channel MPE isolation check
    alloc.set_channel_pitch_bend(1, 48.0)
    alloc.set_channel_aftertouch(1, 0.95)
    alloc.set_channel_cc74(1, 0.88)
    s1 = alloc.allocate(1, 60, 0.8).slot
    assert alloc.slots()[s1].pitch_bend_semitones == 48.0
    alloc.release_note(1, 60)
    alloc.mark_idle(s1)

    s2 = alloc.allocate(2, 64, 0.8).slot
    assert alloc.slots()[s2].pitch_bend_semitones == 0.0
    assert alloc.slots()[s2].aftertouch == 0.0
    assert alloc.slots()[s2].cc74 == 0.5

    # Polyphonic key aftertouch preserved across subsequent note_on on same channel
    synth = FmWavetableSynth(48_000.0, SynthConfig())
    slot_a = synth.note_on(0, 60, 0.8)
    synth.set_note_aftertouch(0, 60, 0.92)
    slot_b = synth.note_on(0, 64, 0.8)
    assert slot_a != slot_b
    assert synth.voice_slots()[slot_a].aftertouch == 0.92
    assert synth.voice_slots()[slot_b].aftertouch == 0.0


def test_hostile_64_voice_stress_and_extreme_frequencies_stay_finite() -> None:
    cfg = SynthConfig(max_voices=MAX_VOICES)
    cfg.wavetable.unison_voices = MAX_UNISON
    cfg.wavetable.unison_detune_cents = 100.0
    cfg.wavetable.wavefold_drive = 16.0
    cfg.wavetable.wavefold_mix = 1.0
    cfg.wavetable.phase_distortion = 0.95
    cfg.wavetable.spectral_tilt = 1.0
    cfg.fm_patch.feedback = 1.0
    for op in cfg.fm_patch.operators:
        op.mod_index = 16.0
        op.freq_mode = FreqMode.Ratio(64.0)

    synth = FmWavetableSynth(48_000.0, cfg)
    for v in range(MAX_VOICES):
        synth.note_on(v % 16, 36 + v, 1.0)
    assert synth.active_voice_count() == MAX_VOICES

    for ch in range(16):
        synth.set_pitch_bend(ch, 96.0)

    l_buf = [0.0] * 256
    r_buf = [0.0] * 256
    for blk in range(4):
        synth.render_block(l_buf, r_buf)
        for i in range(256):
            assert_no_hw_subnormal(l_buf[i], f"64-voice stress blk {blk} L[{i}]")
            assert_no_hw_subnormal(r_buf[i], f"64-voice stress blk {blk} R[{i}]")
            assert abs(l_buf[i]) <= 1.0 + 1.0e-12
            assert abs(r_buf[i]) <= 1.0 + 1.0e-12

    nyq_patch = FmPatchConfig(
        routing=FmRouting.Dx7(32),
        operators=[
            FmOperatorConfig(freq_mode=FreqMode.FixedHz(190_000.0), level=1.0)
            for _ in range(6)
        ],
    )
    fm_voice = FmVoice(48_000.0, nyq_patch)
    fm_voice.note_on(60, nyq_patch)
    for _ in range(64):
        assert fm_voice.process_sample(440.0, 1.0, 1.0, nyq_patch) == 0.0


def test_warrant_mirror_operations_match_contract() -> None:
    assert warrant_validate_sample_rate(8_000) is True
    assert warrant_validate_sample_rate(384_000) is True
    for bad_sr in [7_999, 384_001, -1, True]:
        with raises(SynthError) as exc:
            warrant_validate_sample_rate(bad_sr)
        assert exc.value.kind == "InvalidSampleRate"

    assert warrant_validate_algorithm(1) is True
    assert warrant_validate_algorithm(32) is True
    for bad_alg in [0, 33, True]:
        with raises(SynthError) as exc:
            warrant_validate_algorithm(bad_alg)
        assert exc.value.kind == "InvalidAlgorithm"

    assert warrant_validate_voice_count(64) is True
    for bad_vc in [0, 65, True]:
        with raises(SynthError) as exc:
            warrant_validate_voice_count(bad_vc)
        assert exc.value.kind == "InvalidVoiceCount"

    assert warrant_validate_block_len(4096) is True
    for bad_blk in [0, 4097, True]:
        with raises(SynthError) as exc:
            warrant_validate_block_len(bad_blk)
        assert exc.value.kind == "InvalidBlockSize"

    assert warrant_validate_wavetable_dims(64, 2048) is True
    for bad_nf, bad_fl in [(0, 2048), (65, 2048), (8, 8192), (True, 2048)]:
        with raises(SynthError) as exc:
            warrant_validate_wavetable_dims(bad_nf, bad_fl)
        assert exc.value.kind == "InvalidWavetable"

    assert warrant_validate_midi_event(15, 127, 10_000) is True
    with raises(SynthError) as exc:
        warrant_validate_midi_event(16, 60, 5_000)
    assert exc.value.kind == "OutOfRange"
    with raises(SynthError) as exc:
        warrant_validate_midi_event(0, 128, 5_000)
    assert exc.value.kind == "OutOfRange"
    with raises(SynthError) as exc:
        warrant_validate_midi_event(0, 60, 10_001)
    assert exc.value.kind == "InvalidParameter"

    assert warrant_clamp_feedback_bps(25_000) == 10_000
    assert warrant_clamp_feedback_bps(-25_000) == -10_000
    assert warrant_clamp_mod_index_bps(500_000) == 160_000
    assert warrant_flush_denormal_scaled(0) == 0
    assert warrant_flush_denormal_scaled(1) == 1

    # CWE-190 i64 / u64 integer boundary checks on warrant ops
    with raises(SynthError):
        warrant_clamp_feedback_bps(I64_MAX + 1)
    with raises(SynthError):
        warrant_clamp_feedback_bps(I64_MIN - 1)
    with raises(SynthError):
        warrant_clamp_mod_index_bps(U64_MAX + 1)
    with raises(SynthError):
        warrant_flush_denormal_scaled(U64_MAX + 1)


def test_regression_envelope_absorption_and_peak_hold_stages() -> None:
    sr = 48_000.0
    cfg = OperatorEnvelopeConfig(
        delay_seconds=0.0,
        attack_seconds=0.0,
        decay1_seconds=10.0,
        break_level=1.0 - 1.0e-12,
        decay2_seconds=0.01,
        sustain_level=0.0,
        release_seconds=0.01,
    )
    env = OperatorEnvelope(sr, cfg)
    env.trigger(60, 0.0)
    assert env.next_sample() == 1.0
    assert env.stage() == EnvelopeStage.DECAY1
    for _ in range(485_000):
        env.next_sample()
    assert env.stage() == EnvelopeStage.SUSTAIN
    assert env.current_level() == 0.0

    hold_cfg = OperatorEnvelopeConfig(
        delay_seconds=0.0,
        attack_seconds=0.0,
        decay1_seconds=0.5,
        break_level=1.0,
        decay2_seconds=0.0,
        sustain_level=0.0,
        release_seconds=0.01,
    )
    hold_env = OperatorEnvelope(sr, hold_cfg)
    hold_env.trigger(60, 0.0)
    for _ in range(7_200):
        assert hold_env.next_sample() == 1.0
    assert hold_env.stage() == EnvelopeStage.DECAY1
    for _ in range(17_000):
        hold_env.next_sample()
    assert hold_env.stage() == EnvelopeStage.SUSTAIN
    assert hold_env.current_level() == 0.0


def test_regression_wavetable_sample_bounds_and_shaper_sanitization() -> None:
    with raises(SynthError) as exc:
        WavetableBank.from_frames([[1.0e307] * 64])
    assert exc.value.kind == "InvalidWavetable"
    with raises(SynthError):
        WavetableBank.from_frames([[MAX_WAVETABLE_SAMPLE + 0.01] * 64])
    assert WavetableBank.from_frames([[MAX_WAVETABLE_SAMPLE] * 64]).num_frames() == 1

    for bad in [float("nan"), float("inf"), float("-inf"), -0.0]:
        for val in [
            warp_phase_distortion(bad, 0.5),
            warp_phase_distortion(0.25, bad),
            apply_wavefolder(bad, 4.0, 0.5),
            apply_wavefolder(0.5, bad, bad),
        ]:
            assert math.isfinite(val)
            assert val != 0.0 or math.copysign(1.0, val) > 0.0


def test_regression_fm_quietest_steal_zero_hz_mute_and_allocator_ftz() -> None:
    cfg = SynthConfig(
        max_voices=2,
        steal_policy=StealPolicy.QUIETEST,
        fm_mix=1.0,
        wt_mix=0.0,
    )
    cfg.fm_patch.routing = FmRouting.Dx7(32)
    for op in cfg.fm_patch.operators:
        op.level = 0.0
        op.envelope = OperatorEnvelopeConfig.adsr(0.0, 0.005, 0.0, 0.005)
    cfg.fm_patch.operators[0].level = 1.0

    synth = FmWavetableSynth(48_000.0, cfg)
    slot0 = synth.note_on(0, 60, 1.0)
    synth.render_block([0.0] * 1024, [0.0] * 1024)
    assert synth.voice_slots()[slot0].amp_level == 0.0

    slot1 = synth.note_on(0, 64, 0.6)
    synth.render_block([0.0] * 8, [0.0] * 8)
    assert synth.voice_slots()[slot1].amp_level > 0.5

    stolen_slot = synth.note_on(0, 67, 0.8)
    assert stolen_slot == slot0
    assert synth.voice_slots()[slot1].note == 64

    zero_patch = FmPatchConfig(
        routing=FmRouting.Dx7(32),
        operators=[
            FmOperatorConfig(
                freq_mode=FreqMode.FixedHz(0.0),
                level=1.0,
                envelope=OperatorEnvelopeConfig.adsr(0.0, 0.0, 1.0, 0.01),
            )
            for _ in range(6)
        ],
    )
    fm_voice = FmVoice(48_000.0, zero_patch)
    fm_voice.note_on(60, zero_patch)
    for _ in range(32):
        assert fm_voice.process_sample(440.0, 1.0, 1.0, zero_patch) == 0.0

    alloc = VoiceAllocator(2, StealPolicy.OLDEST)
    tiny = 5.0e-324
    slot = alloc.allocate(0, 60, tiny).slot
    assert alloc.slots()[slot].velocity == 0.0
    alloc.set_channel_pitch_bend(0, tiny)
    alloc.set_channel_aftertouch(0, tiny)
    alloc.set_note_aftertouch(0, 60, tiny)
    alloc.set_channel_cc74(0, tiny)
    alloc.set_channel_pitch_bend(0, -0.0)
    s = alloc.slots()[slot]
    assert_no_hw_subnormal(s.velocity, "alloc velocity")
    assert_no_hw_subnormal(s.pitch_bend_semitones, "alloc pitch_bend")
    assert_no_hw_subnormal(s.aftertouch, "alloc aftertouch")
    assert_no_hw_subnormal(s.cc74, "alloc cc74")


def test_regression_exported_helpers_fft_bank_and_voice_guards() -> None:
    # fft_radix2 rejects empty, non-power-of-two, aliased, non-list, NaN, huge int
    for call in (
        lambda: fft_radix2([], [], True),
        lambda: fft_radix2([1.0] * 5, [0.0] * 5, False),
        lambda: fft_radix2([1.0] * 4, [0.0] * 2, False),
        lambda: fft_radix2((1.0, 0.0), [0.0, 0.0], False),  # type: ignore[arg-type]
        lambda: fft_radix2([1.0, float("nan")], [0.0, 0.0], False),
        lambda: fft_radix2([1.0, 10**400], [0.0, 0.0], False),
    ):
        with raises(SynthError):
            call()
    aliased_fft = [1.0, 0.0, 0.0, 0.0]
    with raises(SynthError):
        fft_radix2(aliased_fft, aliased_fft, False)

    # WavetableBank.__init__, from_frames memoryview, read_mip_sample,
    # and sample_bandlimited
    with raises(SynthError):
        WavetableBank(1, 64, [32], [])
    with raises(SynthError):
        WavetableBank.from_frames(memoryview(b"abcd"))  # type: ignore[arg-type]
    with raises(SynthError):
        WavetableBank.from_frames([memoryview(b"abcd" * 16)])  # type: ignore[list-item]
    bank = WavetableBank.basic_shapes(64)
    with raises(SynthError):
        bank.read_mip_sample("bad", 0, 0)  # type: ignore[arg-type]
    with raises(SynthError):
        bank.read_mip_sample(0, True, 0)  # type: ignore[arg-type]
    sb = bank.sample_bandlimited(
        10**400, 0.0, 440.0, 48_000.0, SampleInterpolation.LINEAR
    )
    assert math.isfinite(sb)
    with raises(SynthError):
        bank.sample_bandlimited(0.0, 0.0, 440.0, 48_000.0, "bad")  # type: ignore[arg-type]

    # warp_phase_distortion, apply_wavefolder, midi_note_to_hz, convex_mix
    assert warp_phase_distortion(10**400, 0.5) == 0.0
    assert apply_wavefolder(10**400, 1.0, 0.5) == 0.0
    for bad_note in (None, True, False):
        with raises(SynthError):
            midi_note_to_hz(bad_note, 0.0)  # type: ignore[arg-type]
    for bad_mix in (
        lambda: convex_mix(10**400, 0.0, 0.5),
        lambda: convex_mix(0.0, 1.0, "bad"),  # type: ignore[arg-type]
        lambda: convex_mix(0.0, 1.0, True),  # type: ignore[arg-type]
    ):
        with raises(SynthError):
            bad_mix()
    assert convex_mix(0.25, 0.75, float("nan")) == 0.25

    # FmOperatorState, FmVoice, WavetableVoiceState guards
    with raises(SynthError):
        FmOperatorState(48_000.0, None)  # type: ignore[arg-type]
    fm_voice = FmVoice(48_000.0, FmPatchConfig())
    with raises(SynthError):
        fm_voice.note_on(60, None)  # type: ignore[arg-type]
    with raises(SynthError):
        fm_voice.carrier_envelope_level(None)  # type: ignore[arg-type]
    with raises(SynthError):
        fm_voice.process_sample(440.0, 1.0, 1.0, None)  # type: ignore[arg-type]
    assert fm_voice.process_sample(10**400, 10**400, 10**400, FmPatchConfig()) == 0.0

    wt_voice = WavetableVoiceState(48_000.0)
    with raises(SynthError):
        wt_voice.note_on("bad")  # type: ignore[arg-type]
    with raises(SynthError):
        wt_voice.process_sample(None, WavetableConfig(), 440.0, 0.0)  # type: ignore[arg-type]
    with raises(SynthError):
        wt_voice.process_sample(bank, None, 440.0, 0.0)  # type: ignore[arg-type]
    assert wt_voice.process_sample(
        bank, WavetableConfig(), 10**400, 10**400
    ) == (0.0, 0.0)

    # Round-2 Regression #1: unvalidated patch/cfg guards, base validate(),
    # trigger huge int, copy_from* type/capacity guards, and _internal_slots
    from synth_fm_wavetable.envelope import (
        Lfo,
        LfoConfig,
        OperatorEnvelope,
        OperatorEnvelopeConfig,
    )
    from synth_fm_wavetable.fm import FmRouting, FreqMode
    from synth_fm_wavetable.voice import VoiceAllocator

    for bad_call in (
        lambda: FreqMode().validate(),
        lambda: FmRouting().validate(),
        lambda: fm_voice.process_sample(
            440.0, 1.0, 1.0, FmPatchConfig(feedback=float("nan"))
        ),
        lambda: fm_voice.carrier_envelope_level(
            FmPatchConfig(feedback=float("nan"))
        ),
        lambda: wt_voice.process_sample(
            bank, WavetableConfig(wt_pos=float("nan")), 440.0, 0.0
        ),
        lambda: fm_voice.copy_from(None),  # type: ignore[arg-type]
        lambda: wt_voice.copy_from(None),  # type: ignore[arg-type]
        lambda: OperatorEnvelope(48_000.0, OperatorEnvelopeConfig()).copy_from(None),  # type: ignore[arg-type]
        lambda: Lfo(48_000.0, LfoConfig()).copy_from(None),  # type: ignore[arg-type]
        lambda: VoiceAllocator(2, StealPolicy.OLDEST).copy_from_existing(None),  # type: ignore[arg-type]
        lambda: VoiceAllocator(2, StealPolicy.OLDEST).copy_from_existing(
            VoiceAllocator(4, StealPolicy.OLDEST)
        ),
    ):
        with raises(SynthError):
            bad_call()

    op_state = FmOperatorState(48_000.0, FmPatchConfig().operators[0])
    with raises(SynthError):
        op_state.copy_from(None)  # type: ignore[arg-type]
    op_state.envelope.trigger(60, 10**400)  # type: ignore[arg-type]
    assert not hasattr(VoiceAllocator(2, StealPolicy.OLDEST), "internal_slots")


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "synth-fm-wavetable/test_hostile_inputs", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
