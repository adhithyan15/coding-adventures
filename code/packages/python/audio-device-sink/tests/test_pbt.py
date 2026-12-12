"""Property-based testing for audio_device_sink using SplitMix64 PRNG (MUS02, VER15)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import Ctx, Suite, expect, run_main
from coding_adventures_test_bootstrap.prng import SplitMix64
from conftest import patch_attr, wrap_ctx_test
from pcm_audio import PCMBuffer, PCMFormat

import audio_device_sink as audio_device_sink_module
from audio_device_sink import (
    MAX_BLOCKING_DURATION_SECONDS,
    MAX_SAMPLE_RATE_HZ,
    PCM16_MAX,
    PCM16_MIN,
    PlaybackReport,
    play_pcm_buffer,
    play_samples,
)


def test_pbt_play_samples_and_buffer_invariants(ctx: Ctx) -> None:
    prng = SplitMix64(ctx.seed ^ 0x0A0D_10D3_71CE_51A4)

    def fake_play(
        samples: list[int], sample_rate_hz: int, channel_count: int
    ) -> tuple[int, int, int, float, str]:
        return (
            len(samples),
            sample_rate_hz,
            channel_count,
            len(samples) / sample_rate_hz,
            "fake-pbt",
        )

    with patch_attr(audio_device_sink_module, "_play_samples", fake_play):
        for _ in range(100):
            rate = 1 + (prng.next_u64() % MAX_SAMPLE_RATE_HZ)
            max_len = min(rate * 600, 512)
            count = prng.next_u64() % (max_len + 1)
            samples = [
                PCM16_MIN + (prng.next_u64() % (PCM16_MAX - PCM16_MIN + 1))
                for _ in range(count)
            ]

            r1 = play_samples(samples, sample_rate_hz=rate)
            r2 = play_samples(tuple(samples), sample_rate_hz=float(rate))
            assert r1 == r2
            assert isinstance(r1, PlaybackReport)
            assert r1.frames_played == count
            assert r1.sample_rate_hz == rate
            assert r1.channel_count == 1
            assert math.isfinite(r1.duration_seconds)
            assert 0.0 <= r1.duration_seconds <= MAX_BLOCKING_DURATION_SECONDS

            if rate <= 192_000:
                buf = PCMBuffer(
                    samples=tuple(samples),
                    pcm_format=PCMFormat(sample_rate_hz=float(rate)),
                )
                rbuf = play_pcm_buffer(buf)
                assert rbuf == r1


def test_pbt_hostile_rates_and_samples_always_fail_cleanly(ctx: Ctx) -> None:
    prng = SplitMix64(ctx.seed ^ 0x0BAD_F00D_1234_5678)

    for _ in range(100):
        bad_rate = MAX_SAMPLE_RATE_HZ + 1 + (prng.next_u64() % 1_000_000)
        expect(lambda r=bad_rate: play_samples([], sample_rate_hz=r)).to_raise(
            ValueError
        )

        bad_sample = (
            PCM16_MAX + 1 + (prng.next_u64() % 100_000)
            if (prng.next_u64() & 1) == 0
            else PCM16_MIN - 1 - (prng.next_u64() % 100_000)
        )
        expect(lambda s=bad_sample: play_samples([s], sample_rate_hz=44_100)).to_raise(
            ValueError
        )


def register_tests(suite: Suite, prefix: str = "pbt") -> None:
    """Register all property-based tests on ``suite``."""
    suite.add(
        f"{prefix}/test_pbt_play_samples_and_buffer_invariants",
        wrap_ctx_test(test_pbt_play_samples_and_buffer_invariants),
    )
    suite.add(
        f"{prefix}/test_pbt_hostile_rates_and_samples_always_fail_cleanly",
        wrap_ctx_test(test_pbt_hostile_rates_and_samples_always_fail_cleanly),
    )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
