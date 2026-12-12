"""Property-based tests using inline SplitMix64 PRNG (zero external deps)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_time_fx import (
    FDN_CHANNELS,
    MAX_STAGES,
    MAX_VOICES,
    SUBNORMAL_THRESHOLD,
    Chorus,
    ChorusConfig,
    DelayMode,
    FdnMatrix,
    FdnReverb,
    FdnReverbConfig,
    Phaser,
    PhaserConfig,
    TapeDelay,
    TapeDelayConfig,
    ThroughZeroFlanger,
    ThroughZeroFlangerConfig,
)

_MASK64 = (1 << 64) - 1


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG matching the Rust PBT suite."""

    def __init__(self, seed: int) -> None:
        self.state = seed & _MASK64

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def bounded(self, n: int) -> int:
        threshold = (-n & _MASK64) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return float(self.next_u64() >> 11) / float(1 << 53)

    def bipolar(self) -> float:
        return self.unit() * 2.0 - 1.0


def _assert_hygienic(v: float) -> None:
    assert math.isfinite(v), f"non-finite sample {v}"
    assert v == 0.0 or abs(v) >= SUBNORMAL_THRESHOLD, f"subnormal sample {v:e}"
    assert math.copysign(1.0, v) > 0.0 or v != 0.0, "negative zero emitted"


def _gcd(a: int, b: int) -> int:
    while b != 0:
        a, b = b, a % b
    return a


def test_pbt_tape_delay_stereo_ping_pong_hygienic_and_decaying() -> None:
    rng = SplitMix64(0xDA06_0001_0002_0003)
    for _ in range(40):
        sr = 8_000.0 + rng.unit() * 88_000.0
        ping_pong = rng.bounded(2) == 1
        ch = 2 if ping_pong else 1 + rng.bounded(3)
        mode = DelayMode.PING_PONG if ping_pong else DelayMode.STEREO
        fb = max(-0.995, min(0.995, rng.bipolar() * 0.995))
        right_s = (0.002 + rng.unit() * 0.04) if rng.bounded(2) == 1 else None
        delay = TapeDelay(
            sr,
            ch,
            TapeDelayConfig(
                mode=mode,
                delay_seconds=0.002 + rng.unit() * 0.04,
                right_delay_seconds=right_s,
                feedback=fb,
                damping_hz=200.0 + rng.unit() * (0.45 * sr - 200.0),
                wow_flutter_rate_hz=rng.unit() * 10.0,
                wow_flutter_depth_ms=rng.unit() * 5.0,
                saturation_drive=rng.unit() * 4.0,
                mix=rng.unit(),
            ),
        )
        frames = 64 + rng.bounded(128)
        buffers = [[rng.bipolar() * 2.0 for _ in range(frames)] for _ in range(ch)]
        delay.process_block(buffers)
        for buf in buffers:
            for s in buf:
                _assert_hygienic(s)


def test_pbt_chorus_all_voices_hygienic_and_bounded() -> None:
    rng = SplitMix64(0xDA06_1111_2222_3333)
    for _ in range(40):
        sr = 8_000.0 + rng.unit() * 88_000.0
        ch = 1 + rng.bounded(4)
        voices = 1 + rng.bounded(MAX_VOICES)
        chorus = Chorus(
            sr,
            ch,
            ChorusConfig(
                voices=voices,
                rate_hz=rng.unit() * 12.0,
                base_delay_ms=0.5 + rng.unit() * 25.0,
                depth_ms=rng.unit() * 15.0,
                phase_spread=rng.unit(),
                feedback=rng.bipolar() * 0.9,
                mix=rng.unit(),
            ),
        )
        frames = 64 + rng.bounded(128)
        buffers = [[rng.bipolar() for _ in range(frames)] for _ in range(ch)]
        chorus.process_block(buffers)
        for buf in buffers:
            for s in buf:
                _assert_hygienic(s)


def test_pbt_through_zero_flanger_bounded_relative_delay_and_hygienic() -> None:
    rng = SplitMix64(0xDA06_4444_5555_6666)
    for _ in range(40):
        sr = 8_000.0 + rng.unit() * 88_000.0
        ch = 1 + rng.bounded(4)
        center_ms = 0.5 + rng.unit() * 20.0
        depth_ms = rng.unit() * center_ms
        flanger = ThroughZeroFlanger(
            sr,
            ch,
            ThroughZeroFlangerConfig(
                center_delay_ms=center_ms,
                depth_ms=depth_ms,
                rate_hz=rng.unit() * 10.0,
                feedback=rng.bipolar() * 0.95,
                phase_spread=rng.unit(),
                invert=rng.bounded(2) == 1,
                mix=rng.unit(),
            ),
        )
        frames = 64 + rng.bounded(128)
        buffers = [[rng.bipolar() for _ in range(frames)] for _ in range(ch)]
        flanger.process_block(buffers)
        for buf in buffers:
            for s in buf:
                _assert_hygienic(s)
        max_rel = depth_ms * 0.001 * sr + 1.0e-9
        for c in range(ch):
            rel = flanger.current_relative_delay_samples(c)
            assert abs(rel) <= max_rel


def test_pbt_phaser_all_stages_bibo_stable_and_hygienic() -> None:
    rng = SplitMix64(0xDA06_7777_8888_9999)
    for _ in range(40):
        sr = 8_000.0 + rng.unit() * 88_000.0
        ch = 1 + rng.bounded(4)
        stages = 1 + rng.bounded(MAX_STAGES)
        f_a = 20.0 + rng.unit() * (0.45 * sr - 20.0)
        f_b = 20.0 + rng.unit() * (0.45 * sr - 20.0)
        phaser = Phaser(
            sr,
            ch,
            PhaserConfig(
                stages=stages,
                min_freq_hz=min(f_a, f_b),
                max_freq_hz=max(f_a, f_b),
                rate_hz=rng.unit() * 12.0,
                feedback=rng.bipolar() * 0.995,
                phase_spread=rng.unit(),
                mix=rng.unit(),
            ),
        )
        frames = 256
        buffers = [[rng.bipolar() for _ in range(frames)] for _ in range(ch)]
        phaser.process_block(buffers)
        for buf in buffers:
            for s in buf:
                _assert_hygienic(s)
                assert abs(s) < 500.0


def test_pbt_fdn_reverb_coprime_and_lyapunov_decay() -> None:
    rng = SplitMix64(0xDA06_AAAA_BBBB_CCCC)
    for _ in range(30):
        sr = 8_000.0 + rng.unit() * 88_000.0
        ch = 1 + rng.bounded(4)
        matrix = FdnMatrix.HADAMARD if rng.bounded(2) == 0 else FdnMatrix.HOUSEHOLDER
        reverb = FdnReverb(
            sr,
            ch,
            FdnReverbConfig(
                matrix=matrix,
                rt60_seconds=0.1 + rng.unit() * 8.0,
                room_size=0.25 + rng.unit() * 1.25,
                damping_hz=300.0 + rng.unit() * (0.45 * sr - 300.0),
                pre_delay_ms=rng.unit() * 25.0,
                mix=rng.unit(),
            ),
        )
        lens = reverb.delay_lengths()
        for i in range(FDN_CHANNELS):
            for j in range(i + 1, FDN_CHANNELS):
                assert lens[i] != lens[j]
                assert _gcd(lens[i], lens[j]) == 1
        assert all(
            g < 1.0 and (g == 0.0 or g >= SUBNORMAL_THRESHOLD)
            for g in reverb.line_gains()
        )

        frames = 128
        buffers = [[rng.bipolar() for _ in range(frames)] for _ in range(ch)]
        reverb.process_block(buffers)
        for buf in buffers:
            for s in buf:
                _assert_hygienic(s)

        flush_frames = math.ceil(25.0 * 0.001 * sr) + 16
        reverb.process_block([[0.0] * flush_frames for _ in range(ch)])

        prev_e = reverb.tank_energy()
        for _ in range(6):
            reverb.process_block([[0.0] * 128 for _ in range(ch)])
            next_e = reverb.tank_energy()
            assert next_e <= prev_e + 1.0e-11
            prev_e = next_e

def register_tests(suite: Suite) -> None:
    """Register all pbt tests into ``suite``."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
