"""Deterministic SplitMix64 property-based tests & Warrant oracle checks (AUD02)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_time_pitch import (
    MAX_INPUT_FRAMES,
    MAX_OUTPUT_FRAMES,
    MAX_SAMPLE_AMPLITUDE,
    MAX_WORK_BUDGET,
    SUBNORMAL_THRESHOLD,
    PhaseVocoder,
    PhaseVocoderConfig,
    TimePitchError,
    WorkBudget,
    WsolaConfig,
    WsolaTimeStretcher,
    canonicalize_output_sample,
    charge_work_budget,
    checked_output_frames_u64,
    clamp_sample_micro,
    flush_denormal,
    flush_subnormal_abs,
    validate_channels,
    validate_frame_size,
    validate_input_frames,
    validate_pitch_milli,
    validate_sample_rate_int,
    validate_search_window,
    validate_time_ratio_milli,
)

_MASK64 = 0xFFFF_FFFF_FFFF_FFFF


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG matching the Rust PBT harness."""

    def __init__(self, seed: int) -> None:
        self.state = seed & _MASK64

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def bounded(self, n: int) -> int:
        threshold = ((-n) & _MASK64) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return float(self.next_u64() >> 11) / float(1 << 53)


def _assert_hygienic(samples: list[float]) -> None:
    for s in samples:
        assert math.isfinite(s)
        assert abs(s) <= MAX_SAMPLE_AMPLITUDE
        assert s == 0.0 or abs(s) >= SUBNORMAL_THRESHOLD
        assert not (s == 0.0 and math.copysign(1.0, s) == -1.0)


def test_pbt_warrant_exact_domain_oracles() -> None:
    rng = SplitMix64(0xA0D2_1111_2222_3333)
    for _ in range(300):
        frames = rng.bounded(MAX_INPUT_FRAMES + 500)
        ratio_milli = 200 + rng.bounded(4000)
        try:
            out = checked_output_frames_u64(frames, ratio_milli)
            expected = (frames * ratio_milli + 500) // 1_000
            assert out == expected <= MAX_OUTPUT_FRAMES
            assert 250 <= ratio_milli <= 4_000
            assert frames <= MAX_INPUT_FRAMES
        except TimePitchError:
            assert (
                ratio_milli < 250
                or ratio_milli > 4_000
                or frames > MAX_INPUT_FRAMES
                or ((frames * ratio_milli + 500) // 1_000) > MAX_OUTPUT_FRAMES
            )

        rem = rng.bounded(MAX_WORK_BUDGET + 1)
        cost = rng.bounded(MAX_WORK_BUDGET + 1)
        wb = WorkBudget(rem)
        try:
            wb.charge(cost)
            assert cost <= rem
            assert wb.remaining() == rem - cost
            assert charge_work_budget(rem, cost) == rem - cost
        except TimePitchError as err:
            assert err.kind == "LimitExceeded"
            assert wb.remaining() == 0

        sr = rng.bounded(400_000)
        if sr == 0 or sr < 8_000 or sr > 384_000:
            try:
                validate_sample_rate_int(sr)
                raise AssertionError("expected error")
            except TimePitchError:
                pass
        else:
            assert validate_sample_rate_int(sr) == sr

        ch = rng.bounded(20)
        if ch == 0 or ch > 16:
            try:
                validate_channels(ch)
                raise AssertionError("expected error")
            except TimePitchError:
                pass
        else:
            assert validate_channels(ch) == ch

        assert validate_time_ratio_milli(250 + rng.bounded(3751)) >= 250
        assert validate_pitch_milli(rng.bounded(48001) - 24000) <= 24000
        assert validate_frame_size(1 << (6 + rng.bounded(8))) >= 64
        assert validate_search_window(rng.bounded(1025)) <= 1024
        assert validate_input_frames(rng.bounded(1000)) < 1000

        s_raw = rng.bounded(3_000_000) - 1_500_000
        clamped = clamp_sample_micro(s_raw)
        assert -1_000_000 <= clamped <= 1_000_000
        assert flush_subnormal_abs(0, rng.bounded(100)) == 0
        assert flush_denormal(1.0e-32) == 0.0
        assert canonicalize_output_sample(-0.0) == 0.0


def test_pbt_wsola_and_vocoder_hygiene_and_output_lengths() -> None:
    rng = SplitMix64(0xA0D2_4444_5555_6666)
    for _ in range(16):
        sr = (16_000.0, 44_100.0, 48_000.0)[rng.bounded(3)]
        ch = 1 + rng.bounded(4)
        ratio = 0.5 + rng.unit() * 1.5
        frames = 256 + rng.bounded(512)
        freq = 220.0 + rng.unit() * 440.0
        sig = [
            0.4 * math.sin(2.0 * math.pi * freq * float(f) / sr + float(c) * 0.2)
            for f in range(frames)
            for c in range(ch)
        ]

        w_out = WsolaTimeStretcher.render_offline(
            WsolaConfig(
                sample_rate_hz=sr,
                channels=ch,
                time_ratio=ratio,
                frame_size=128,
                search_window=32,
            ),
            sig,
        )
        assert len(w_out) == round(float(frames) * ratio) * ch
        _assert_hygienic(w_out)

        semi = (rng.unit() * 12.0) - 6.0
        pv_out = PhaseVocoder.render_offline(
            PhaseVocoderConfig(
                sample_rate_hz=sr,
                channels=ch,
                time_ratio=ratio,
                pitch_semitones=semi,
                frame_size=128,
                formant_preserving=(rng.bounded(2) == 0),
                cepstral_order=16,
            ),
            sig,
        )
        assert len(pv_out) == round(float(frames) * ratio) * ch
        _assert_hygienic(pv_out)


def register_tests(suite: Suite) -> None:
    """Register all PBT tests."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
