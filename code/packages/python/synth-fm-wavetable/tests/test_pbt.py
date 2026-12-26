"""Deterministic SplitMix64 Property-Based Tests (PBT) for ``synth_fm_wavetable``."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    raises,
    register_namespace,
    run_main,
)

from synth_fm_wavetable import (
    MAX_DX7_ALGORITHMS,
    NUM_OPERATORS,
    SUBNORMAL_THRESHOLD,
    CustomFmRouting,
    FmOperatorConfig,
    FmPatchConfig,
    FmRouting,
    FmVoice,
    FmWavetableSynth,
    FreqMode,
    LfoConfig,
    LfoWaveform,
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
)


def assert_clean_sample(x: float, ctx: str) -> None:
    """Assert sample is finite, subnormal-free, and not negative zero."""
    assert math.isfinite(x), f"{ctx}: non-finite sample {x}"
    assert x == 0.0 or abs(x) >= SUBNORMAL_THRESHOLD, f"{ctx}: subnormal {x:e}"
    if x == 0.0:
        assert math.copysign(1.0, x) > 0.0, f"{ctx}: -0.0 emitted"


def test_pbt_random_fm_patches_remain_finite_bounded_and_subnormal_free() -> None:
    rng = SplitMix64(0x5359_4E30_3246_4D01)

    for trial in range(80):
        sr = 8_000.0 + rng.next_unit_f64() * (384_000.0 - 8_000.0)
        use_custom = (rng.next_u64() & 3) == 0
        if use_custom:
            matrix = [[0.0] * NUM_OPERATORS for _ in range(NUM_OPERATORS)]
            carrier_weights = [0.0] * NUM_OPERATORS
            feedback = [0.0] * NUM_OPERATORS
            for i in range(NUM_OPERATORS):
                carrier_weights[i] = (
                    rng.next_unit_f64() if (rng.next_u64() & 1) == 0 else 0.0
                )
                feedback[i] = rng.next_bipolar_f64()
                for j in range(NUM_OPERATORS):
                    if i != j and (rng.next_u64() % 3) == 0:
                        matrix[i][j] = rng.next_bipolar_f64() * 16.0
            routing: FmRouting = FmRouting.Custom(
                CustomFmRouting(
                    matrix=matrix,
                    carrier_weights=carrier_weights,
                    feedback=feedback,
                )
            )
        else:
            alg = (rng.next_u64() % MAX_DX7_ALGORITHMS) + 1
            routing = FmRouting.Dx7(alg)

        operators: list[FmOperatorConfig] = []
        for _ in range(NUM_OPERATORS):
            freq_mode: FreqMode = (
                FreqMode.FixedHz(rng.next_unit_f64() * 20_000.0)
                if (rng.next_u64() & 3) == 0
                else FreqMode.Ratio(rng.next_unit_f64() * 16.0)
            )
            operators.append(
                FmOperatorConfig(
                    freq_mode=freq_mode,
                    detune_cents=rng.next_bipolar_f64() * 1200.0,
                    level=rng.next_unit_f64(),
                    mod_index=rng.next_unit_f64() * 16.0,
                    velocity_sensitivity=rng.next_unit_f64(),
                    key_rate_scaling=rng.next_unit_f64(),
                    envelope=OperatorEnvelopeConfig(
                        delay_seconds=rng.next_unit_f64() * 0.005,
                        attack_seconds=rng.next_unit_f64() * 0.02,
                        decay1_seconds=rng.next_unit_f64() * 0.03,
                        break_level=rng.next_unit_f64(),
                        decay2_seconds=rng.next_unit_f64() * 0.03,
                        sustain_level=rng.next_unit_f64(),
                        release_seconds=rng.next_unit_f64() * 0.02,
                    ),
                )
            )

        patch = FmPatchConfig(
            routing=routing,
            feedback=rng.next_bipolar_f64(),
            operators=operators,
        )
        voice = FmVoice(sr, patch)
        note = rng.next_u64() % 128
        vel = rng.next_unit_f64()
        note_hz = 20.0 + rng.next_unit_f64() * 15_000.0
        mod_scale = rng.next_unit_f64() * 2.0

        voice.note_on(note, patch)
        for s_idx in range(128):
            if s_idx == 80:
                voice.note_off()
            out = voice.process_sample(note_hz, vel, mod_scale, patch)
            assert_clean_sample(out, f"FM trial {trial} sample {s_idx}")
            assert abs(out) <= 1.0 + 1.0e-12


def test_pbt_random_wavetable_banks_and_unison_stay_bounded_and_finite() -> None:
    rng = SplitMix64(0x5359_4E30_3257_5402)
    valid_lens = [64, 128, 256, 512, 1024]

    for trial in range(40):
        num_frames = (rng.next_u64() % 8) + 1
        frame_len = valid_lens[rng.next_u64() % len(valid_lens)]
        frames = [
            [rng.next_bipolar_f64() for _ in range(frame_len)]
            for _ in range(num_frames)
        ]
        bank = WavetableBank.from_frames(frames)

        sr = 8_000.0 + rng.next_unit_f64() * 184_000.0
        cfg = WavetableConfig(
            wt_pos=rng.next_unit_f64(),
            interpolation=(
                SampleInterpolation.LINEAR
                if (rng.next_u64() & 1) == 0
                else SampleInterpolation.CUBIC_HERMITE
            ),
            unison_voices=(rng.next_u64() % 8) + 1,
            unison_detune_cents=rng.next_unit_f64() * 100.0,
            stereo_spread=rng.next_unit_f64(),
            phase_distortion=rng.next_unit_f64(),
            wavefold_drive=1.0 + rng.next_unit_f64() * 15.0,
            wavefold_mix=rng.next_unit_f64(),
            spectral_tilt=rng.next_bipolar_f64(),
        )
        cfg.validate()

        wt = WavetableVoiceState(sr)
        wt.note_on(cfg.unison_voices)
        note_hz = 20.0 + rng.next_unit_f64() * (0.6 * sr)
        wt_mod = rng.next_bipolar_f64() * 0.5

        for s_idx in range(128):
            l_val, r_val = wt.process_sample(bank, cfg, note_hz, wt_mod)
            assert_clean_sample(l_val, f"WT trial {trial} L[{s_idx}]")
            assert_clean_sample(r_val, f"WT trial {trial} R[{s_idx}]")
            assert abs(l_val) <= 4.0 and abs(r_val) <= 4.0


def test_pbt_voice_allocator_invariants_and_mpe_isolation() -> None:
    rng = SplitMix64(0x5359_4E30_3256_4F03)
    policies = [
        StealPolicy.OLDEST,
        StealPolicy.QUIETEST,
        StealPolicy.LOWEST,
        StealPolicy.HIGHEST,
    ]

    for policy in policies:
        max_v = (rng.next_u64() % 32) + 1
        alloc = VoiceAllocator(max_v, policy)
        expected_bend = [0.0] * 16
        expected_cc74 = [0.5] * 16

        for step in range(500):
            ch = rng.next_u64() % 16
            note = rng.next_u64() % 128
            op = rng.next_u64() % 6
            if op in (0, 1):
                vel = rng.next_unit_f64()
                out = alloc.allocate(ch, note, vel)
                assert out.slot < max_v
                slot_val = alloc.slots()[out.slot]
                assert slot_val.channel == ch
                assert slot_val.pitch_bend_semitones == expected_bend[ch]
                assert slot_val.cc74 == expected_cc74[ch]
            elif op == 2:
                alloc.release_note(ch, note)
            elif op == 3:
                bend = rng.next_bipolar_f64() * 96.0
                alloc.set_channel_pitch_bend(ch, bend)
                expected_bend[ch] = bend if abs(bend) >= SUBNORMAL_THRESHOLD else 0.0
            elif op == 4:
                cc = rng.next_unit_f64()
                alloc.set_channel_cc74(ch, cc)
                expected_cc74[ch] = cc if cc >= SUBNORMAL_THRESHOLD else 0.0
            else:
                slot = rng.next_u64() % max_v
                lvl = rng.next_unit_f64()
                alloc.set_amp_level(slot, lvl)
            assert alloc.active_count() <= max_v, f"step {step}: active > max"


def test_pbt_synth_determinism_and_transactional_error_atomicity() -> None:
    rng = SplitMix64(0x5359_4E30_3253_5904)
    waveforms = [
        LfoWaveform.SINE,
        LfoWaveform.TRIANGLE,
        LfoWaveform.SAW,
        LfoWaveform.SQUARE,
    ]

    shared_bank = WavetableBank.basic_shapes(512)

    for trial in range(10):
        sr = 44_100.0 + rng.next_unit_f64() * 51_900.0
        cfg = SynthConfig(
            max_voices=(rng.next_u64() % 8) + 1,
            fm_mix=rng.next_unit_f64(),
            wt_mix=rng.next_unit_f64(),
            master_gain=rng.next_unit_f64() * 2.0,
            soft_clip=(rng.next_u64() & 1) == 0,
            lfo=LfoConfig(
                waveform=waveforms[rng.next_u64() % 4],
                rate_hz=rng.next_unit_f64() * 20.0,
                initial_phase=rng.next_unit_f64(),
            ),
        )

        if trial == 0:
            synth_a = FmWavetableSynth(sr, cfg)
            synth_b = FmWavetableSynth(sr, cfg)
        else:
            synth_a = FmWavetableSynth.with_wavetable(sr, cfg, shared_bank)
            synth_b = FmWavetableSynth.with_wavetable(sr, cfg, shared_bank)

        for step in range(10):
            ch = rng.next_u64() % 16
            note = 24 + (rng.next_u64() % 72)
            vel = 0.1 + rng.next_unit_f64() * 0.9
            if step % 3 == 2:
                synth_a.note_off(ch, note)
                synth_b.note_off(ch, note)
            else:
                synth_a.note_on(ch, note, vel)
                synth_b.note_on(ch, note, vel)

            blk_len = (rng.next_u64() % 64) + 1
            la = [0.0] * blk_len
            ra = [0.0] * blk_len
            lb = [0.0] * blk_len
            rb = [0.0] * blk_len

            synth_a.render_block(la, ra)
            synth_b.render_block(lb, rb)

            assert la == lb, f"trial {trial} step {step}: L determinism mismatch"
            assert ra == rb, f"trial {trial} step {step}: R determinism mismatch"

            for i in range(blk_len):
                assert_clean_sample(
                    la[i], f"PBT synth trial {trial} step {step} L[{i}]"
                )
                assert_clean_sample(
                    ra[i], f"PBT synth trial {trial} step {step} R[{i}]"
                )

            bad_l = [123.0] * 17
            bad_r = [456.0] * 16
            with raises(SynthError) as exc:
                synth_a.render_block(bad_l, bad_r)
            assert exc.value.kind == "InvalidBlockSize"
            assert bad_l == [123.0] * 17
            assert bad_r == [456.0] * 16
            assert synth_a.voice_slots() == synth_b.voice_slots()


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "synth-fm-wavetable/test_pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
