"""Deterministic property-based tests using inline SplitMix64 (`SYN01`)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from synth_subtractive import (
    MAX_UNISON,
    MAX_VOICES,
    SUBNORMAL_THRESHOLD,
    AdsrConfig,
    FilterKind,
    FilterMode,
    LadderFilter,
    LadderFilterConfig,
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

U64_MASK = 0xFFFF_FFFF_FFFF_FFFF


class _SplitMix64:
    def __init__(self, seed: int) -> None:
        self.state = seed & U64_MASK

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MASK
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MASK
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MASK
        return (z ^ (z >> 31)) & U64_MASK

    def next_unit(self) -> float:
        return float(self.next_u64() >> 11) / float(1 << 53)

    def range_float(self, lo: float, hi: float) -> float:
        return lo + (hi - lo) * self.next_unit()

    def range_int(self, lo: int, hi_inclusive: int) -> int:
        return lo + (self.next_u64() % (hi_inclusive - lo + 1))


def test_pbt_polyblep_oscillator_determinism_and_boundedness() -> None:
    rng = _SplitMix64(0x5359_4E30_3101_0001)
    waveforms = list(OscWaveform)
    for _ in range(48):
        sr = rng.range_float(8_000.0, 192_000.0)
        wf = waveforms[rng.range_int(0, len(waveforms) - 1)]
        cfg = PolyBlepOscConfig(
            waveform=wf,
            freq_hz=rng.range_float(20.0, 0.45 * sr),
            duty_cycle=rng.range_float(0.05, 0.95),
            unison_voices=rng.range_int(1, MAX_UNISON),
            detune_cents=rng.range_float(0.0, 1_200.0),
            stereo_spread=rng.range_float(0.0, 1.0),
            seed=rng.next_u64(),
        )
        a = PolyBlepOscillator(sr, cfg)
        b = PolyBlepOscillator(sr, cfg)
        frames = rng.range_int(16, 128)
        al, ar = [0.0] * frames, [0.0] * frames
        bl, br = [0.0] * frames, [0.0] * frames
        a.render_stereo_block(al, ar)
        b.render_stereo_block(bl, br)
        for i in range(frames):
            assert al[i] == bl[i]
            assert ar[i] == br[i]
            assert math.isfinite(al[i]) and abs(al[i]) <= 1.5
            assert math.isfinite(ar[i]) and abs(ar[i]) <= 1.5
            assert al[i] == 0.0 or abs(al[i]) >= SUBNORMAL_THRESHOLD


def test_pbt_zdf_svf_lyapunov_decay_and_bounded_output() -> None:
    rng = _SplitMix64(0x5359_4E30_3102_0002)
    modes = list(FilterMode)
    for _ in range(48):
        sr = rng.range_float(1_000.0, 192_000.0)
        svf = ZdfSvfFilter(
            sr,
            ZdfSvfConfig(
                mode=modes[rng.range_int(0, 3)],
                cutoff_hz=rng.range_float(20.0, 0.45 * sr),
                resonance=rng.range_float(0.0, 0.995),
                drive=rng.range_float(0.1, 10.0),
            ),
        )
        assert svf.g_coeff() >= SUBNORMAL_THRESHOLD
        for _ in range(24):
            kind = rng.range_int(0, 3)
            if kind == 0:
                x = 1.7976931348623157e308
            elif kind == 1:
                x = -1.7976931348623157e308
            elif kind == 2:
                x = rng.range_float(-1.0, 1.0)
            else:
                x = 1.0e-312
            y = svf.process_sample(x)
            assert math.isfinite(y)
            assert y == 0.0 or abs(y) >= SUBNORMAL_THRESHOLD

        prev_e = svf.total_energy_sq()
        for step in range(96):
            if step % 7 == 0:
                svf.set_cutoff(rng.range_float(20.0, 0.45 * sr))
            y = svf.process_sample(0.0)
            assert math.isfinite(y)
            e = svf.total_energy_sq()
            assert math.isfinite(e)
            assert e <= prev_e + 1.0e-12 * max(1.0, prev_e)
            prev_e = e


def test_pbt_ladder_filter_stability() -> None:
    rng = _SplitMix64(0x5359_4E30_3103_0003)
    modes = list(FilterMode)
    for _ in range(36):
        sr = rng.range_float(1_000.0, 192_000.0)
        lad = LadderFilter(
            sr,
            LadderFilterConfig(
                mode=modes[rng.range_int(0, 3)],
                cutoff_hz=rng.range_float(20.0, 0.45 * sr),
                resonance=rng.range_float(0.0, 0.99),
                drive=rng.range_float(0.1, 10.0),
            ),
        )
        assert lad.g_coeff() >= SUBNORMAL_THRESHOLD
        for _ in range(48):
            kind = rng.range_int(0, 3)
            if kind == 0:
                x = 1.7976931348623157e308
            elif kind == 1:
                x = -1.7976931348623157e308
            elif kind == 2:
                x = rng.range_float(-2.0, 2.0)
            else:
                x = -1.0e-315
            y = lad.process_sample(x)
            assert math.isfinite(y) and abs(y) < 1.0e4
            assert y == 0.0 or abs(y) >= SUBNORMAL_THRESHOLD

        start_e = lad.total_energy_sq()
        for _ in range(512):
            assert math.isfinite(lad.process_sample(0.0))
        assert lad.total_energy_sq() <= start_e + 1.0e-12


def test_pbt_voice_allocator_and_synth_chunk_invariance() -> None:
    rng = _SplitMix64(0x5359_4E30_3104_0004)
    for policy in StealPolicy:
        for _ in range(8):
            max_v = rng.range_int(1, MAX_VOICES)
            alloc = VoiceAllocator(max_v, policy)
            for _ in range(120):
                ch = rng.range_int(0, 15)
                note = rng.range_int(0, 127)
                if rng.next_unit() < 0.7:
                    idx, _ = alloc.allocate(ch, note, rng.range_float(0.05, 1.0))
                    alloc.set_amp_level(idx, rng.range_float(0.0, 1.0))
                else:
                    for idx in alloc.release(ch, note):
                        if rng.next_unit() < 0.5:
                            alloc.mark_idle(idx)
                assert alloc.active_count() <= max_v

    kinds = (FilterKind.ZDF_SVF, FilterKind.LADDER)
    lfo_waves = list(LfoWaveform)
    for _ in range(16):
        sr = rng.range_float(22_050.0, 96_000.0)
        cfg = SubtractiveSynthConfig(
            max_voices=rng.range_int(2, 12),
            osc1_waveform=OscWaveform.SAW,
            osc2_waveform=OscWaveform.SQUARE,
            unison_voices=rng.range_int(1, 4),
            filter_kind=kinds[rng.range_int(0, 1)],
            filter_cutoff_hz=rng.range_float(100.0, 0.4 * sr),
            filter_resonance=rng.range_float(0.0, 0.9),
            lfo_config=LfoConfig(
                waveform=lfo_waves[rng.range_int(0, 4)],
                rate_hz=rng.range_float(0.1, 20.0),
                bipolar=True,
                seed=rng.next_u64(),
            ),
            amp_adsr=AdsrConfig(
                attack_seconds=0.002,
                decay_seconds=0.05,
                sustain_level=0.7,
                release_seconds=0.05,
            ),
        )
        whole = SubtractiveSynth(sr, cfg)
        chunked = SubtractiveSynth(sr, cfg)
        for ch in range(3):
            note = rng.range_int(36, 84)
            vel = rng.range_float(0.2, 1.0)
            bend = rng.range_float(-96.0, 96.0)
            cc74 = rng.range_float(0.0, 1.0)
            at = rng.range_float(0.0, 1.0)
            for s in (whole, chunked):
                s.note_on(ch, note, vel)
                s.set_pitch_bend(ch, bend)
                s.set_cc74(ch, cc74)
                s.set_aftertouch(ch, at)

        total = 128
        split = rng.range_int(1, total - 1)
        wl, wr = [0.0] * total, [0.0] * total
        whole.render_block(wl, wr)

        cl1, cr1 = [0.0] * split, [0.0] * split
        cl2, cr2 = [0.0] * (total - split), [0.0] * (total - split)
        chunked.render_block(cl1, cr1)
        chunked.render_block(cl2, cr2)
        cl = cl1 + cl2
        cr = cr1 + cr2
        assert wl == cl
        assert wr == cr


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "synth-subtractive/test_pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
