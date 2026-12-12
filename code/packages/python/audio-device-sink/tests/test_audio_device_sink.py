from __future__ import annotations

import sys

from coding_adventures_test_bootstrap import Suite, expect, run_main
from conftest import patch_attr, wrap_test
from pcm_audio import PCMBuffer, PCMFormat

import audio_device_sink as audio_device_sink_module
from audio_device_sink import (
    AudioDeviceError,
    PlaybackReport,
    play_pcm_buffer,
    play_samples,
)


def test_play_samples_normalizes_and_delegates_to_native_boundary() -> None:
    captured: dict[str, object] = {}

    def fake_play_samples(
        samples: list[int], sample_rate_hz: int, channel_count: int
    ) -> tuple[int, int, int, float, str]:
        captured.update(
            samples=samples,
            sample_rate_hz=sample_rate_hz,
            channel_count=channel_count,
        )
        return (3, sample_rate_hz, channel_count, 3 / sample_rate_hz, "fake")

    with patch_attr(audio_device_sink_module, "_play_samples", fake_play_samples):
        report = play_samples([0, 100, -100], sample_rate_hz=44_100.0)

    assert captured == {
        "samples": [0, 100, -100],
        "sample_rate_hz": 44_100,
        "channel_count": 1,
    }
    assert report == PlaybackReport(
        frames_played=3,
        sample_rate_hz=44_100,
        channel_count=1,
        duration_seconds=3 / 44_100,
        backend_name="fake",
    )


def test_play_pcm_buffer_adapts_existing_pcm_buffer() -> None:
    captured: dict[str, object] = {}

    def fake_play_samples(
        samples: list[int], sample_rate_hz: int, channel_count: int
    ) -> tuple[int, int, int, float, str]:
        captured.update(
            samples=samples,
            sample_rate_hz=sample_rate_hz,
            channel_count=channel_count,
        )
        return (2, sample_rate_hz, channel_count, 2 / sample_rate_hz, "fake")

    buffer = PCMBuffer(
        samples=(0, 32767),
        pcm_format=PCMFormat(sample_rate_hz=22_050),
    )

    with patch_attr(audio_device_sink_module, "_play_samples", fake_play_samples):
        report = play_pcm_buffer(buffer)

    assert captured == {
        "samples": [0, 32767],
        "sample_rate_hz": 22_050,
        "channel_count": 1,
    }
    assert report.frames_played == 2


_BAD_SAMPLES = [True, 32_768, -32_769, object()]
_BAD_RATES = [True, 0, -1, 44_100.5, float("nan"), object()]


def _check_invalid_pcm_value(bad_sample: object) -> None:
    expect(lambda: play_samples([bad_sample], sample_rate_hz=44_100)).to_raise(
        (TypeError, ValueError)
    )


def _check_invalid_sample_rate(bad_rate: object) -> None:
    expect(lambda: play_samples([], sample_rate_hz=bad_rate)).to_raise(
        (TypeError, ValueError)
    )


def test_play_samples_rejects_non_mono_channel_counts() -> None:
    expect(lambda: play_samples([], sample_rate_hz=44_100, channel_count=2)).to_raise(
        ValueError, "mono"
    )


def test_play_pcm_buffer_requires_pcm_buffer_shape() -> None:
    expect(lambda: play_pcm_buffer(object())).to_raise(TypeError, "PCMBuffer")


def test_empty_native_playback_returns_report_without_opening_device() -> None:
    report = play_samples([], sample_rate_hz=44_100)

    assert report == PlaybackReport(
        frames_played=0,
        sample_rate_hz=44_100,
        channel_count=1,
        duration_seconds=0.0,
        backend_name="coreaudio",
    )


def test_private_native_boundary_rejects_bool_samples() -> None:
    expect(lambda: audio_device_sink_module._play_samples([True], 44_100, 1)).to_raise(
        ValueError, "signed 16-bit PCM"
    )


def test_non_macos_non_empty_playback_raises_readable_error() -> None:
    if sys.platform == "darwin":
        return
    expect(lambda: play_samples([0], sample_rate_hz=44_100)).to_raise(
        AudioDeviceError, "Core Audio"
    )


def test_module_exports_remain_stable() -> None:
    assert audio_device_sink_module.__all__ == [
        "AudioDeviceError",
        "MAX_BLOCKING_DURATION_SECONDS",
        "MAX_SAMPLE_RATE_HZ",
        "PCM16_MAX",
        "PCM16_MIN",
        "PlaybackReport",
        "__version__",
        "play_pcm_buffer",
        "play_samples",
    ]


def register_tests(suite: Suite, prefix: str = "unit") -> None:
    """Register all unit tests on ``suite``."""
    for fn in (
        test_play_samples_normalizes_and_delegates_to_native_boundary,
        test_play_pcm_buffer_adapts_existing_pcm_buffer,
        test_play_samples_rejects_non_mono_channel_counts,
        test_play_pcm_buffer_requires_pcm_buffer_shape,
        test_empty_native_playback_returns_report_without_opening_device,
        test_private_native_boundary_rejects_bool_samples,
        test_non_macos_non_empty_playback_raises_readable_error,
        test_module_exports_remain_stable,
    ):
        suite.add(f"{prefix}/{fn.__name__}", wrap_test(fn))

    for idx, bad_sample in enumerate(_BAD_SAMPLES):
        suite.add(
            f"{prefix}/invalid_pcm_value_{idx}",
            wrap_test(lambda v=bad_sample: _check_invalid_pcm_value(v)),
        )

    for idx, bad_rate in enumerate(_BAD_RATES):
        suite.add(
            f"{prefix}/invalid_sample_rate_{idx}",
            wrap_test(lambda r=bad_rate: _check_invalid_sample_rate(r)),
        )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
