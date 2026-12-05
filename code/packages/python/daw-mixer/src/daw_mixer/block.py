"""Multichannel planar ``AudioBlock`` with checked sizing and atomic conversion.

Layout is **channel-major** (``samples[ch * frames + frame]``)::

    ch 0: [ f_0, f_1, ..., f_{N-1} ]
    ch 1: [ f_0, f_1, ..., f_{N-1} ]
    ...
    ch C-1: [ f_0, f_1, ..., f_{N-1} ]
"""

from __future__ import annotations

import math
import struct
from collections.abc import Sequence

from daw_mixer.error import (
    F32_MAX,
    MixerError,
    _to_finite_float_or_raise,
    checked_sample_count,
    f64_to_f32_audio,
    f64_to_f32_finite,
    f64_to_i16_pcm,
    flush_denormal_unchecked,
    validate_finite,
    validate_sample_rate,
)

_F64_EPSILON: float = 2.220446049250313e-16


class AudioBlock:
    """Bounded multichannel ``float`` audio block (``1..=16`` ch, ``1..=65536`` fr)."""

    __slots__ = ("_channels", "_frames", "_sample_rate_hz", "_samples")

    def __init__(self, channels: int, frames: int, sample_rate_hz: float) -> None:
        """Allocate a zero-initialized ``AudioBlock`` after validating bounds."""
        total = checked_sample_count(channels, frames)
        sr = validate_sample_rate(sample_rate_hz)
        self._channels: int = channels
        self._frames: int = frames
        self._sample_rate_hz: float = sr
        self._samples: list[float] = [0.0] * total

    @classmethod
    def new(cls, channels: int, frames: int, sample_rate_hz: float) -> AudioBlock:
        """Construct a zero-initialized ``AudioBlock``."""
        return cls(channels, frames, sample_rate_hz)

    @classmethod
    def from_channels(
        cls,
        sample_rate_hz: float,
        channel_data: Sequence[Sequence[float]],
    ) -> AudioBlock:
        """Construct an ``AudioBlock`` from planar channel sequences."""
        if not isinstance(channel_data, Sequence) or isinstance(
            channel_data, str | bytes | bytearray
        ):
            raise MixerError.out_of_range(
                "channel_data", "channel_data must be a sequence of channels"
            )
        channels = len(channel_data)
        for ch_idx, ch in enumerate(channel_data):
            if not isinstance(ch, Sequence) or isinstance(ch, str | bytes | bytearray):
                raise MixerError.out_of_range(
                    "channel_data", f"channel {ch_idx} must be a sequence"
                )
        frames = len(channel_data[0]) if channels > 0 else 0
        total = checked_sample_count(channels, frames)
        sr = validate_sample_rate(sample_rate_hz)

        for ch_idx, ch in enumerate(channel_data):
            if len(ch) != frames:
                raise MixerError.dimension_mismatch(
                    f"{frames} frames in channel {ch_idx}", f"{len(ch)} frames"
                )
            for s in ch:
                validate_finite("sample", s)

        samples: list[float] = []
        for ch in channel_data:
            for s in ch:
                samples.append(validate_finite("sample", s))

        block = cls.__new__(cls)
        block._channels = channels
        block._frames = frames
        block._sample_rate_hz = sr
        block._samples = samples
        assert len(block._samples) == total
        return block

    @classmethod
    def from_interleaved_f64(
        cls,
        channels: int,
        frames: int,
        sample_rate_hz: float,
        interleaved: Sequence[float],
    ) -> AudioBlock:
        """Construct an ``AudioBlock`` from interleaved ``f64`` samples."""
        total = checked_sample_count(channels, frames)
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(interleaved, Sequence) or isinstance(
            interleaved, str | bytes | bytearray
        ):
            raise MixerError.out_of_range(
                "interleaved", "interleaved must be a sequence of floats"
            )
        if len(interleaved) != total:
            raise MixerError.dimension_mismatch(
                f"{total} interleaved samples", f"{len(interleaved)} samples"
            )
        cleaned = [validate_finite("sample", s) for s in interleaved]

        samples = [0.0] * total
        for f in range(frames):
            base = f * channels
            for ch in range(channels):
                samples[ch * frames + f] = cleaned[base + ch]

        block = cls.__new__(cls)
        block._channels = channels
        block._frames = frames
        block._sample_rate_hz = sr
        block._samples = samples
        return block

    @classmethod
    def from_interleaved_f32(
        cls,
        channels: int,
        frames: int,
        sample_rate_hz: float,
        interleaved: Sequence[float],
    ) -> AudioBlock:
        """Construct an ``AudioBlock`` from interleaved ``f32`` samples."""
        total = checked_sample_count(channels, frames)
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(interleaved, Sequence) or isinstance(
            interleaved, str | bytes | bytearray
        ):
            raise MixerError.out_of_range(
                "interleaved", "interleaved must be a sequence of floats"
            )
        if len(interleaved) != total:
            raise MixerError.dimension_mismatch(
                f"{total} interleaved samples", f"{len(interleaved)} samples"
            )

        cleaned: list[float] = []
        for s in interleaved:
            fx = _to_finite_float_or_raise(s, as_output=False, field="sample")
            if abs(fx) > F32_MAX:
                raise MixerError.non_finite_input("sample")
            f32_val = float(struct.unpack("!f", struct.pack("!f", fx))[0])
            cleaned.append(flush_denormal_unchecked(f32_val))

        samples = [0.0] * total
        for f in range(frames):
            base = f * channels
            for ch in range(channels):
                samples[ch * frames + f] = cleaned[base + ch]

        block = cls.__new__(cls)
        block._channels = channels
        block._frames = frames
        block._sample_rate_hz = sr
        block._samples = samples
        return block

    def channels(self) -> int:
        """Number of channels (``1..=MAX_CHANNELS``)."""
        return self._channels

    def frames(self) -> int:
        """Number of frames per channel (``1..=MAX_BLOCK_FRAMES``)."""
        return self._frames

    def sample_rate_hz(self) -> float:
        """Sample rate in Hertz."""
        return self._sample_rate_hz

    def sample_count(self) -> int:
        """Total sample count (``channels * frames``)."""
        return len(self._samples)

    def samples(self) -> list[float]:
        """Return a copy of all planar channel-major samples."""
        return list(self._samples)

    def clone(self) -> AudioBlock:
        """Return a deep copy of this ``AudioBlock``."""
        dup = AudioBlock.__new__(AudioBlock)
        dup._channels = self._channels
        dup._frames = self._frames
        dup._sample_rate_hz = self._sample_rate_hz
        dup._samples = list(self._samples)
        return dup

    def clear(self) -> None:
        """Zero all samples in the block to ``+0.0``."""
        self._samples = [0.0] * len(self._samples)

    def sanitize(self) -> None:
        """Flush all subnormals and ``-0.0`` in-place to ``+0.0``."""
        for s in self._samples:
            if not math.isfinite(s):
                raise MixerError.non_finite_output()
        self._samples = [flush_denormal_unchecked(s) for s in self._samples]

    def _validate_channel_index(self, ch: int) -> int:
        if isinstance(ch, bool) or not isinstance(ch, int) or ch < 0:
            raise MixerError.out_of_range(
                "channel", f"channel must be non-negative int, got {ch!r}"
            )
        if ch >= self._channels:
            raise MixerError.out_of_range(
                "channel", f"channel {ch} >= {self._channels}"
            )
        return ch

    def channel(self, ch: int) -> list[float]:
        """Return a copy of the frame slice for channel ``ch``."""
        c = self._validate_channel_index(ch)
        start = c * self._frames
        return self._samples[start : start + self._frames]

    def set_channel(self, ch: int, values: Sequence[float]) -> None:
        """Atomically overwrite channel ``ch`` after validating length and floats."""
        c = self._validate_channel_index(ch)
        if not isinstance(values, Sequence) or isinstance(
            values, str | bytes | bytearray
        ):
            raise MixerError.out_of_range("values", "values must be a sequence")
        if len(values) != self._frames:
            raise MixerError.dimension_mismatch(
                f"{self._frames} frames", f"{len(values)} frames"
            )
        cleaned = [validate_finite("sample", s) for s in values]
        start = c * self._frames
        self._samples[start : start + self._frames] = cleaned

    def check_compatible(self, other: AudioBlock) -> None:
        """Verify matching geometry ``(channels, frames, sample_rate_hz)``."""
        if not isinstance(other, AudioBlock):
            raise MixerError.out_of_range("other", "expected AudioBlock")
        if self._channels != other._channels or self._frames != other._frames:
            raise MixerError.dimension_mismatch(
                f"{self._channels}ch x {self._frames}fr",
                f"{other._channels}ch x {other._frames}fr",
            )
        if abs(self._sample_rate_hz - other._sample_rate_hz) > _F64_EPSILON:
            raise MixerError.dimension_mismatch(
                f"{self._sample_rate_hz} Hz", f"{other._sample_rate_hz} Hz"
            )

    def copy_from(self, src: AudioBlock) -> None:
        """Atomically copy ``src`` into ``self``."""
        self.check_compatible(src)
        cleaned = [validate_finite("sample", s) for s in src._samples]
        self._samples = cleaned

    def accumulate_from(self, src: AudioBlock, gain: float) -> None:
        """Atomically accumulate ``src * gain`` into ``self``."""
        self.check_compatible(src)
        g = validate_finite("gain", gain)
        new_samples: list[float] = []
        for dst_s, src_s in zip(self._samples, src._samples, strict=True):
            if not math.isfinite(dst_s) or not math.isfinite(src_s):
                raise MixerError.non_finite_input("sample")
            total = dst_s + src_s * g
            if not math.isfinite(total):
                raise MixerError.non_finite_output()
            new_samples.append(flush_denormal_unchecked(total))
        self._samples = new_samples

    def to_interleaved_f64(self, out: list[float]) -> None:
        """Export samples atomically to interleaved ``f64``."""
        if not isinstance(out, list):
            raise MixerError.out_of_range("out", "out must be a mutable list")
        if len(out) != len(self._samples):
            raise MixerError.dimension_mismatch(
                f"{len(self._samples)} samples", f"{len(out)} samples"
            )
        for s in self._samples:
            if not math.isfinite(s):
                raise MixerError.non_finite_output()
        rendered = [0.0] * len(self._samples)
        for f in range(self._frames):
            base = f * self._channels
            for ch in range(self._channels):
                rendered[base + ch] = flush_denormal_unchecked(
                    self._samples[ch * self._frames + f]
                )
        out[:] = rendered

    def to_interleaved_f32(self, out: list[float]) -> None:
        """Export samples atomically to interleaved ``f32`` in ``[-1.0, 1.0]``."""
        if not isinstance(out, list):
            raise MixerError.out_of_range("out", "out must be a mutable list")
        if len(out) != len(self._samples):
            raise MixerError.dimension_mismatch(
                f"{len(self._samples)} samples", f"{len(out)} samples"
            )
        for s in self._samples:
            f64_to_f32_audio(s)
        rendered = [0.0] * len(self._samples)
        for f in range(self._frames):
            base = f * self._channels
            for ch in range(self._channels):
                rendered[base + ch] = f64_to_f32_audio(
                    self._samples[ch * self._frames + f]
                )
        out[:] = rendered

    def to_interleaved_f32_finite(self, out: list[float]) -> None:
        """Export samples atomically to finite interleaved ``f32`` bounds."""
        if not isinstance(out, list):
            raise MixerError.out_of_range("out", "out must be a mutable list")
        if len(out) != len(self._samples):
            raise MixerError.dimension_mismatch(
                f"{len(self._samples)} samples", f"{len(out)} samples"
            )
        for s in self._samples:
            f64_to_f32_finite(s)
        rendered = [0.0] * len(self._samples)
        for f in range(self._frames):
            base = f * self._channels
            for ch in range(self._channels):
                rendered[base + ch] = f64_to_f32_finite(
                    self._samples[ch * self._frames + f]
                )
        out[:] = rendered

    def to_interleaved_i16(self, out: list[int]) -> None:
        """Export samples atomically to interleaved ``i16`` PCM in ``[-1.0, 1.0]``."""
        if not isinstance(out, list):
            raise MixerError.out_of_range("out", "out must be a mutable list")
        if len(out) != len(self._samples):
            raise MixerError.dimension_mismatch(
                f"{len(self._samples)} samples", f"{len(out)} samples"
            )
        for s in self._samples:
            f64_to_i16_pcm(s)
        rendered = [0] * len(self._samples)
        for f in range(self._frames):
            base = f * self._channels
            for ch in range(self._channels):
                rendered[base + ch] = f64_to_i16_pcm(
                    self._samples[ch * self._frames + f]
                )
        out[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, AudioBlock):
            return NotImplemented
        return (
            self._channels == other._channels
            and self._frames == other._frames
            and self._sample_rate_hz == other._sample_rate_hz
            and self._samples == other._samples
        )

    def __repr__(self) -> str:
        return (
            f"AudioBlock(channels={self._channels}, frames={self._frames}, "
            f"sample_rate_hz={self._sample_rate_hz})"
        )
