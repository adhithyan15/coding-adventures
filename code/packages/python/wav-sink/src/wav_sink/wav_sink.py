"""Serialize PCM buffers into deterministic RIFF/WAVE bytes.

This module is *pure*.  It never opens a file, reads the environment or asks
the operating system anything.  Where bytes go to or come from is the caller's
decision, expressed as one of two tiny capabilities::

    PCMBuffer --to_wav_bytes--> bytes --write_bytes--> WavByteSink   (injected)
    PCMBuffer <--from_wav_bytes-- bytes <--read_bytes-- WavByteSource (injected)

A sink can write, and nothing else; a source can read, and nothing else.  A
program that wants real files builds them in ``wav_sink.host``; a test (or a
browser, or a network service) passes any object with the same single method.

The CWE-400 (resource exhaustion) and CWE-20 (input validation) checks live
here.  The CWE-22 (path traversal / symlink) checks live with the only code
that has paths: ``wav_sink.host``.
"""

from __future__ import annotations

import math
import wave
from collections.abc import Callable
from io import BytesIO
from typing import Protocol

from oscillator import (
    MAX_DURATION_SECONDS,
    MAX_SAMPLE_RATE_HZ,
    MAX_SAMPLES,
)
from pcm_audio import (
    MAX_CHANNELS,
    MAX_WAV_BYTES,
    PCMBuffer,
    from_wav_bytes,
)


class WavByteSink(Protocol):
    """Authority to write one WAV container.  Deliberately a single method."""

    def write_bytes(self, data: bytes) -> None:
        """Replace the destination's content with ``data``."""
        ...


class WavByteSource(Protocol):
    """Authority to read one WAV container.  Deliberately a single method."""

    def read_bytes(self, limit: int) -> bytes:
        """Return the source's content, reading at most ``limit`` bytes."""
        ...


def _safe_repr(value: object) -> str:
    """Bounded O(1) representation for error messages (CWE-190 / CWE-400)."""
    if isinstance(value, bool):
        return repr(value)
    if isinstance(value, int):
        if value < -1_000_000 or value > 1_000_000:
            return "<out-of-range int>"
        return str(value)
    if isinstance(value, float):
        return repr(value)
    if isinstance(value, str):
        if len(value) > 64:
            return f"<str len={len(value)}>"
        return repr(value)
    return f"<{type(value).__name__}>"


def calc_total_wav_bytes(payload: int) -> int:
    """Calculate total WAV container bytes for a given PCM payload length.

    A standard canonical RIFF/WAVE header occupies exactly 44 bytes.
    """
    if isinstance(payload, bool) or not isinstance(payload, int):
        raise TypeError(f"payload must be an int, got {type(payload).__name__}")
    if payload < 0:
        raise ValueError(
            f"payload must be non-negative, got {_safe_repr(payload)}"
        )
    return 44 + payload


def check_wav_size_bounds(size: int) -> bool:
    """Check if total WAV byte size is within valid bounds [44, MAX_WAV_BYTES]."""
    if isinstance(size, bool) or not isinstance(size, int):
        return False
    return 44 <= size <= MAX_WAV_BYTES


# A serializer turns (channels, sample width, frame rate, PCM frames) into a
# RIFF/WAVE container.
RiffEncoder = Callable[[int, int, int, bytes], bytes]


def _encode_riff(
    channel_count: int, sample_width: int, sample_rate: int, frames: bytes
) -> bytes:
    """The standard-library serializer: PCM frames in, WAV bytes out."""
    output = BytesIO()
    with wave.open(output, "wb") as wav_file:
        wav_file.setnchannels(channel_count)
        wav_file.setsampwidth(sample_width)
        wav_file.setframerate(sample_rate)
        wav_file.writeframes(frames)
    return output.getvalue()


def _wav_byte_limit(max_wav_bytes: int | None) -> int:
    """Resolve a caller's byte limit.  It may only *tighten* ``MAX_WAV_BYTES``.

    ====================  ==========================
    ``max_wav_bytes``     effective limit
    ====================  ==========================
    ``None``              ``MAX_WAV_BYTES``
    positive int          ``min(MAX_WAV_BYTES, it)``
    ``<= 0``, bool, other ``ValueError``
    ====================  ==========================
    """
    if max_wav_bytes is None:
        return MAX_WAV_BYTES
    if type(max_wav_bytes) is not int or max_wav_bytes <= 0:
        raise ValueError(
            f"max_wav_bytes must be a positive int, got {_safe_repr(max_wav_bytes)}"
        )
    return min(MAX_WAV_BYTES, max_wav_bytes)


def _describe_limit(limit: int) -> str:
    """Name the limit that was hit: the built-in one, or the caller's own."""
    name = "MAX_WAV_BYTES" if limit == MAX_WAV_BYTES else "max_wav_bytes"
    return f"{name} ({limit})"


def to_wav_bytes(
    pcm_buffer: PCMBuffer,
    *,
    max_wav_bytes: int | None = None,
    encode: RiffEncoder | None = None,
) -> bytes:
    """Write a mono signed-16-bit PCM buffer into a deterministic WAV container.

    ``max_wav_bytes`` may lower (never raise) ``MAX_WAV_BYTES``.  ``encode`` is
    the container serializer; its output is checked against the same limit.
    """
    limit = _wav_byte_limit(max_wav_bytes)
    if encode is None:
        encode = _encode_riff
    if not isinstance(pcm_buffer, PCMBuffer):
        raise ValueError("pcm_buffer must be a PCMBuffer")

    raw_count = pcm_buffer.sample_count
    sample_count = raw_count() if callable(raw_count) else raw_count
    if not isinstance(sample_count, int) or isinstance(sample_count, bool):
        sample_count = len(pcm_buffer.samples)
    if sample_count < 0:
        raise ValueError(
            f"sample count {_safe_repr(sample_count)} must be non-negative"
        )
    sample_count = max(sample_count, len(pcm_buffer.samples))
    if sample_count > MAX_SAMPLES:
        raise ValueError(
            f"sample count {_safe_repr(sample_count)} exceeds "
            f"MAX_SAMPLES ({MAX_SAMPLES})"
        )

    channel_count = pcm_buffer.pcm_format.channel_count
    if isinstance(channel_count, bool) or not isinstance(channel_count, int):
        raise TypeError("channel_count must be an integer")
    if channel_count < 1 or channel_count > MAX_CHANNELS:
        raise ValueError(
            f"channel count {_safe_repr(channel_count)} "
            f"out of range [1, {MAX_CHANNELS}]"
        )

    bit_depth = pcm_buffer.pcm_format.bit_depth
    if isinstance(bit_depth, bool) or not isinstance(bit_depth, int):
        raise TypeError("bit_depth must be an integer")
    sample_width = pcm_buffer.pcm_format.sample_width_bytes
    if isinstance(sample_width, bool) or not isinstance(sample_width, int):
        raise TypeError("sample_width_bytes must be an integer")
    if sample_width != 2:
        raise ValueError(
            f"unsupported sample width {_safe_repr(sample_width)} bytes; "
            "only 16-bit PCM (2 bytes) is supported"
        )

    sample_rate_hz = pcm_buffer.pcm_format.sample_rate_hz
    if isinstance(sample_rate_hz, bool) or not isinstance(sample_rate_hz, (int, float)):
        raise TypeError("sample_rate_hz must be numeric")
    try:
        sr_float = float(sample_rate_hz)
    except OverflowError as exc:
        raise ValueError(
            f"sample_rate_hz overflows float range: {_safe_repr(sample_rate_hz)}"
        ) from exc
    if math.isnan(sr_float) or math.isinf(sr_float):
        raise ValueError("sample_rate_hz must not be NaN or Inf")
    if sr_float <= 0.0 or sr_float > MAX_SAMPLE_RATE_HZ:
        raise ValueError(
            f"sample_rate_hz must be between 1 and {MAX_SAMPLE_RATE_HZ}, "
            f"got {sr_float}"
        )
    if not math.isfinite(1.0 / sr_float):
        raise ValueError(f"sample_rate_hz subnormal {sr_float} has non-finite period")

    sample_rate = pcm_buffer.pcm_format.integer_sample_rate()
    if isinstance(sample_rate, bool) or not isinstance(sample_rate, int):
        raise TypeError("integer_sample_rate must return an integer")
    if sample_rate <= 0 or sample_rate > int(MAX_SAMPLE_RATE_HZ):
        raise ValueError(
            f"integer sample rate must be between 1 and {int(MAX_SAMPLE_RATE_HZ)}"
        )

    frames = sample_count // channel_count if channel_count > 0 else sample_count
    duration = frames / sr_float
    if duration > MAX_DURATION_SECONDS:
        raise ValueError(
            f"duration {duration:.3f}s exceeds "
            f"MAX_DURATION_SECONDS ({MAX_DURATION_SECONDS}s)"
        )

    payload_size = sample_count * sample_width
    total_wav_size = calc_total_wav_bytes(payload_size)
    if not check_wav_size_bounds(total_wav_size) or total_wav_size > limit:
        raise ValueError(
            f"total WAV bytes {total_wav_size} exceeds {_describe_limit(limit)}"
        )

    raw_frames = pcm_buffer.to_little_endian_bytes()
    result = encode(channel_count, sample_width, sample_rate, raw_frames)
    if not isinstance(result, (bytes, bytearray)):
        raise TypeError("encode must return bytes or bytearray")
    if len(result) > limit:
        raise ValueError(
            f"serialized WAV size ({len(result)}) exceeds {_describe_limit(limit)}"
        )
    return bytes(result)


def write_wav(
    sink: WavByteSink,
    pcm_buffer: PCMBuffer,
    *,
    max_wav_bytes: int | None = None,
) -> int:
    """Serialize ``pcm_buffer`` into ``sink`` and return the bytes written.

    The buffer is encoded and bounds-checked *before* the sink is touched, so a
    bad buffer never truncates an existing destination.
    """
    wav_bytes = to_wav_bytes(pcm_buffer, max_wav_bytes=max_wav_bytes)
    sink.write_bytes(wav_bytes)
    return len(wav_bytes)


def read_wav(
    source: WavByteSource,
    *,
    max_wav_bytes: int | None = None,
) -> PCMBuffer:
    """Read one WAV container from ``source`` and parse it into a PCMBuffer.

    The source is asked for one byte more than the limit, which is how an
    oversized input is told apart from one that exactly fits.  Its answer is
    checked, not trusted.
    """
    limit = _wav_byte_limit(max_wav_bytes)
    wav_bytes = source.read_bytes(limit + 1)
    if not isinstance(wav_bytes, (bytes, bytearray)):
        raise TypeError("read_bytes must return bytes or bytearray")
    if len(wav_bytes) > limit:
        raise ValueError(
            f"Read bytes ({len(wav_bytes)}) exceed {_describe_limit(limit)}"
        )
    if len(wav_bytes) < 44:
        raise ValueError(
            f"WAV size ({len(wav_bytes)} bytes) is smaller than "
            "RIFF header (44 bytes)"
        )
    return from_wav_bytes(bytes(wav_bytes))
