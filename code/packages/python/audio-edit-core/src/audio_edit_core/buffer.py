"""Immutable backing audio buffer pool (``BufferId`` and ``AudioSource``).

Backing audio buffers are write-once immutable assets stored in an
``AudioDocument``. Editing operations manipulate lightweight piece-table
descriptors rather than copying or mutating backing sample arrays.
"""

from __future__ import annotations

from collections.abc import Sequence

from audio_edit_core.error import (
    MAX_SAMPLE_AMPLITUDE,
    MAX_TOTAL_FRAMES,
    U64_MAX,
    EditError,
    canonicalize_sample,
    validate_channel_count,
    validate_sample_rate,
    validate_u64,
)

_U32_MAX: int = 0xFFFF_FFFF


class BufferId:
    """Opaque handle identifying an immutable ``AudioSource`` in a document."""

    __slots__ = ("_raw",)

    def __init__(self, raw: int) -> None:
        if isinstance(raw, bool) or not isinstance(raw, int):
            raise EditError.invalid_parameter(
                "buffer_id", f"must be a u32 integer, got {type(raw).__name__}"
            )
        if raw < 0 or raw > _U32_MAX:
            raise EditError.invalid_parameter(
                "buffer_id", f"{raw} out of u32 range [0, {_U32_MAX}]"
            )
        self._raw = raw

    def as_u32(self) -> int:
        """Return the raw unsigned 32-bit identifier."""
        return self._raw

    @property
    def raw(self) -> int:
        """Raw unsigned 32-bit identifier."""
        return self._raw

    def __eq__(self, other: object) -> bool:
        if isinstance(other, BufferId):
            return self._raw == other._raw
        return NotImplemented

    def __lt__(self, other: object) -> bool:
        if isinstance(other, BufferId):
            return self._raw < other._raw
        return NotImplemented

    def __hash__(self) -> int:
        return hash(self._raw)

    def __repr__(self) -> str:
        return f"BufferId({self._raw})"


class AudioSource:
    """Validated, immutable multi-channel ``float`` audio buffer.

    Enforces:
    - ``sample_rate_hz`` in ``[8000, 384000]``
    - ``1 <= channel_count <= MAX_CHANNELS`` (``16``)
    - Uniform channel frame length ``1 <= len_frames <= MAX_TOTAL_FRAMES``
    - Every sample finite, bounded by ``MAX_SAMPLE_AMPLITUDE`` (``1.0e6``), and
      FTZ-canonicalized (``-0.0`` and subnormals flushed to ``+0.0``).
    """

    __slots__ = ("_sample_rate_hz", "_channels", "_len_frames")

    def __init__(
        self,
        sample_rate_hz: int,
        channels: Sequence[Sequence[float]],
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if isinstance(channels, (str, bytes, bytearray)) or not isinstance(
            channels, Sequence
        ):
            raise EditError.invalid_parameter(
                "channels", "channels must be a sequence of sample sequences"
            )
        ch_count = validate_channel_count(len(channels))

        first_ch = channels[0]
        if isinstance(first_ch, (str, bytes, bytearray)) or not isinstance(
            first_ch, Sequence
        ):
            raise EditError.invalid_parameter(
                "channels", "channel 0 must be a sequence of finite floats"
            )
        frame_count = len(first_ch)
        if frame_count == 0:
            raise EditError.invalid_parameter(
                "channels", "audio source must contain at least 1 frame"
            )
        if frame_count > U64_MAX:
            raise EditError.limit_exceeded(
                "MAX_TOTAL_FRAMES", frame_count, MAX_TOTAL_FRAMES
            )
        if frame_count > MAX_TOTAL_FRAMES:
            raise EditError.limit_exceeded(
                "MAX_TOTAL_FRAMES", frame_count, MAX_TOTAL_FRAMES
            )

        clean_channels: list[tuple[float, ...]] = []
        for ch_idx in range(ch_count):
            ch = channels[ch_idx]
            if isinstance(ch, (str, bytes, bytearray)) or not isinstance(ch, Sequence):
                raise EditError.invalid_parameter(
                    "channels", f"channel {ch_idx} must be a sequence of finite floats"
                )
            if len(ch) != frame_count:
                raise EditError.invalid_parameter(
                    "channels",
                    f"channel {ch_idx} length {len(ch)} does not match "
                    f"channel 0 length {frame_count}",
                )
            clean_samples: list[float] = []
            for sample in ch:
                clean = canonicalize_sample("sample", sample)
                if abs(clean) > MAX_SAMPLE_AMPLITUDE:
                    raise EditError.invalid_parameter(
                        "sample",
                        f"|{clean}| exceeds MAX_SAMPLE_AMPLITUDE "
                        f"({MAX_SAMPLE_AMPLITUDE})",
                    )
                clean_samples.append(clean)
            clean_channels.append(tuple(clean_samples))

        self._sample_rate_hz = sr
        self._channels = tuple(clean_channels)
        self._len_frames = frame_count

    def sample_rate_hz(self) -> int:
        """Return the audio sample rate in Hertz."""
        return self._sample_rate_hz

    def channel_count(self) -> int:
        """Return the number of channels (``1..=MAX_CHANNELS``)."""
        return len(self._channels)

    def len_frames(self) -> int:
        """Return the number of frames in each channel."""
        return self._len_frames

    def channels(self) -> tuple[tuple[float, ...], ...]:
        """Borrow the canonicalized immutable per-channel sample tuples."""
        return self._channels

    def sample_at(self, channel: int, frame: int) -> float:
        """Read one sample at ``(channel, frame)`` with bounds validation."""
        if isinstance(channel, bool) or not isinstance(channel, int):
            raise EditError.out_of_bounds("source channel index")
        if channel < 0 or channel >= len(self._channels):
            raise EditError.out_of_bounds("source channel index")
        idx = validate_u64(frame, "source frame index", field="frame")
        if idx >= self._len_frames:
            raise EditError.out_of_bounds("source frame index")
        return self._channels[channel][idx]

    def __eq__(self, other: object) -> bool:
        if isinstance(other, AudioSource):
            return (
                self._sample_rate_hz == other._sample_rate_hz
                and self._channels == other._channels
            )
        return NotImplemented

    def __repr__(self) -> str:
        return (
            f"AudioSource(sample_rate_hz={self._sample_rate_hz}, "
            f"channels={len(self._channels)}, len_frames={self._len_frames})"
        )
