"""Automatic Plugin Delay Compensation (PDC) helpers, bounded multichannel
``DelayLine`` ring buffers, and ``DryWetAligner`` phase-alignment utilities
(``AUD08``).

.. code-block:: text

    Dry branch (latency = D_dry) ──► DelayLine(max - D_dry) ──┐
                                                              ├──► mix(dry, wet)
    Wet branch (latency = D_wet) ──► DelayLine(max - D_wet) ──┘
                                       all branches arrive at max(D_dry, D_wet)

Every buffer size is computed with checked ``U64`` arithmetic, enforced against
``MAX_LATENCY_SAMPLES`` and ``MAX_ALLOC_BYTES``, and every block pass checks
``WorkBudget`` upfront and validates all samples before mutating state.
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_routing_graph.budget import WorkBudget, resolve_work_budget
from audio_routing_graph.error import (
    MAX_CHANNELS,
    MAX_GAIN,
    MAX_LATENCY_SAMPLES,
    MAX_RENDER_BLOCK_FRAMES,
    MAX_SAMPLE_AMPLITUDE,
    U64_MAX,
    AllocTracker,
    RoutingError,
    canonicalize_f64,
    checked_alloc_bytes,
    validate_channel_count,
    validate_float_no_bool,
    validate_mutable_sequence_bounds,
    validate_sequence_bounds,
    validate_u64,
)
from audio_routing_graph.warrant_ops import compute_branch_delay_u64


def compute_delay_buffer_frames(
    delay_samples: int, block_frames: int
) -> int:
    """Compute safe staging/ring buffer capacity ``delay_samples + block_frames``."""
    delay = validate_u64("delay_samples", delay_samples)
    frames = validate_u64("block_frames", block_frames)
    if delay > MAX_LATENCY_SAMPLES:
        raise RoutingError.limit_exceeded(
            "MAX_LATENCY_SAMPLES", delay, MAX_LATENCY_SAMPLES
        )
    if frames > MAX_RENDER_BLOCK_FRAMES:
        raise RoutingError.limit_exceeded(
            "MAX_RENDER_BLOCK_FRAMES", frames, MAX_RENDER_BLOCK_FRAMES
        )
    total = delay + frames
    if total > U64_MAX:
        raise RoutingError.arithmetic_overflow("delay buffer frames")
    return total


class DelayLine:
    """Multichannel sample-accurate delay compensation ring buffer.

    When ``delay_samples == 0``, the delay line allocates zero sample memory
    and acts as an exact pass-through while still validating and
    FTZ-canonicalizing every sample.
    """

    def __init__(
        self,
        channels: int,
        delay_samples: int,
        alloc: AllocTracker | None = None,
    ) -> None:
        ch = validate_channel_count(channels)
        delay = validate_u64("delay_samples", delay_samples)
        if delay > MAX_LATENCY_SAMPLES:
            raise RoutingError.limit_exceeded(
                "MAX_LATENCY_SAMPLES", delay, MAX_LATENCY_SAMPLES
            )
        if alloc is not None and not isinstance(alloc, AllocTracker):
            raise RoutingError.invalid_parameter(
                "alloc",
                f"expected AllocTracker or None, got {type(alloc).__name__}",
            )
        elem_count = ch * delay
        if elem_count > U64_MAX:
            raise RoutingError.arithmetic_overflow("delay line sample count")
        byte_count = checked_alloc_bytes(
            elem_count, 8, "delay line buffer"
        )
        if alloc is not None:
            alloc.reserve(byte_count)

        self._channels: int = ch
        self._delay_samples: int = delay
        self._write_pos: int = 0
        self._buffer: list[float] = [0.0] * elem_count
        self._allocated_bytes: int = byte_count

    @classmethod
    def new(cls, channels: int, delay_samples: int) -> DelayLine:
        """Construct a ``DelayLine`` without an external ``AllocTracker``."""
        return cls(channels, delay_samples, alloc=None)

    @classmethod
    def new_tracked(
        cls, channels: int, delay_samples: int, alloc: AllocTracker
    ) -> DelayLine:
        """Construct a ``DelayLine``, reserving its buffer bytes in ``alloc``."""
        if not isinstance(alloc, AllocTracker):
            raise RoutingError.invalid_parameter(
                "alloc", f"expected AllocTracker, got {type(alloc).__name__}"
            )
        return cls(channels, delay_samples, alloc=alloc)

    def channels(self) -> int:
        """Configured audio channel count (``1..=MAX_CHANNELS``)."""
        return self._channels

    def delay_samples(self) -> int:
        """Configured delay compensation length in samples."""
        return self._delay_samples

    def allocated_bytes(self) -> int:
        """Tracked buffer bytes owned by this delay line."""
        return self._allocated_bytes

    def release_tracked(self, alloc: AllocTracker) -> None:
        """Release tracked allocation bytes when discarding a tracked line."""
        if not isinstance(alloc, AllocTracker):
            raise RoutingError.invalid_parameter(
                "alloc", f"expected AllocTracker, got {type(alloc).__name__}"
            )
        alloc.release(self._allocated_bytes)
        self._allocated_bytes = 0
        self._delay_samples = 0
        self._write_pos = 0
        self._buffer = []

    def reset(self) -> None:
        """Zero the delay buffer and reset the ring cursor to ``0``."""
        self._buffer = [0.0] * len(self._buffer)
        self._write_pos = 0

    def process_block(
        self,
        input_blocks: Sequence[Sequence[float]],
        output_blocks: MutableSequence[MutableSequence[float]],
        budget: WorkBudget | None = None,
    ) -> None:
        """Process a multichannel block through the delay line atomically.

        - Validates channel counts and frame bounds upfront before reading data.
        - Checks upfront ``WorkBudget`` availability.
        - Rejects ``bool``, non-finite, or out-of-range samples before mutating
          the internal ring buffer or caller ``output_blocks``, while keeping
          spent ``WorkBudget`` permanently deducted.
        """
        b = resolve_work_budget(budget)
        in_seq = validate_sequence_bounds(
            input_blocks, "channels", MAX_CHANNELS
        )
        out_seq = validate_mutable_sequence_bounds(
            output_blocks, "channels", MAX_CHANNELS
        )
        if len(in_seq) != self._channels or len(out_seq) != self._channels:
            raise RoutingError.invalid_parameter(
                "channels",
                f"expected {self._channels} channels, "
                f"got input={len(in_seq)} output={len(out_seq)}",
            )

        in_channels: list[Sequence[object]] = []
        out_channels: list[MutableSequence[object]] = []
        for ch in range(self._channels):
            in_ch = validate_sequence_bounds(
                in_seq[ch],
                "frames",
                MAX_RENDER_BLOCK_FRAMES,
                "MAX_RENDER_BLOCK_FRAMES",
            )
            out_ch = validate_mutable_sequence_bounds(
                out_seq[ch],
                "frames",
                MAX_RENDER_BLOCK_FRAMES,
                "MAX_RENDER_BLOCK_FRAMES",
            )
            in_channels.append(in_ch)
            out_channels.append(out_ch)

        frames = len(in_channels[0])
        seen_out_ids: set[int] = set()
        for ch in range(self._channels):
            oid = id(out_channels[ch])
            if oid in seen_out_ids:
                raise RoutingError.invalid_parameter(
                    "output_blocks", "output channel buffers must not alias"
                )
            seen_out_ids.add(oid)
            if len(in_channels[ch]) != frames or len(out_channels[ch]) != frames:
                raise RoutingError.invalid_parameter(
                    "frames",
                    f"channel {ch} slice length mismatch (expected {frames})",
                )

        work_units = max(frames * self._channels, 1)
        if work_units > U64_MAX:
            raise RoutingError.arithmetic_overflow("delay block work units")
        b.check_available(work_units)

        if frames == 0:
            b.charge(1)
            return

        # Pass 1: validate every sample and charge WorkBudget permanently
        # before mutating ring state or caller output buffers.
        clean_channels: list[list[float]] = []
        for ch in range(self._channels):
            row: list[float] = []
            for s in in_channels[ch]:
                b.charge(1)
                row.append(
                    canonicalize_f64("sample", s, MAX_SAMPLE_AMPLITUDE)
                )
            clean_channels.append(row)

        # Pass 2: all samples are verified finite and bounded; apply delay.
        if self._delay_samples == 0:
            for ch in range(self._channels):
                out_ch = out_channels[ch]
                src_ch = clean_channels[ch]
                for f in range(frames):
                    out_ch[f] = src_ch[f]
            return

        d = self._delay_samples
        pos = self._write_pos
        buf = self._buffer
        for f in range(frames):
            for ch in range(self._channels):
                idx = ch * d + pos
                delayed = buf[idx]
                buf[idx] = clean_channels[ch][f]
                out_channels[ch][f] = delayed
            pos += 1
            if pos == d:
                pos = 0
        self._write_pos = pos


@dataclass(frozen=True, slots=True)
class DryWetAlignment:
    """Exact dry/wet latency compensation parameters in samples."""

    dry_delay_samples: int
    wet_delay_samples: int
    aligned_latency_samples: int

    def __post_init__(self) -> None:
        for fname, fval in (
            ("dry_delay_samples", self.dry_delay_samples),
            ("wet_delay_samples", self.wet_delay_samples),
            ("aligned_latency_samples", self.aligned_latency_samples),
        ):
            v = validate_u64(fname, fval)
            if v > MAX_LATENCY_SAMPLES:
                raise RoutingError.limit_exceeded(
                    "MAX_LATENCY_SAMPLES", v, MAX_LATENCY_SAMPLES
                )


def compute_dry_wet_alignment(
    dry_latency_samples: int, wet_latency_samples: int
) -> DryWetAlignment:
    """Compute exact phase-alignment delay lengths for parallel dry & wet paths."""
    dry_lat = validate_u64("dry_latency_samples", dry_latency_samples)
    wet_lat = validate_u64("wet_latency_samples", wet_latency_samples)
    if dry_lat > MAX_LATENCY_SAMPLES:
        raise RoutingError.limit_exceeded(
            "MAX_LATENCY_SAMPLES", dry_lat, MAX_LATENCY_SAMPLES
        )
    if wet_lat > MAX_LATENCY_SAMPLES:
        raise RoutingError.limit_exceeded(
            "MAX_LATENCY_SAMPLES", wet_lat, MAX_LATENCY_SAMPLES
        )
    aligned = max(dry_lat, wet_lat)
    dry_comp = compute_branch_delay_u64(aligned, dry_lat, 0)
    wet_comp = compute_branch_delay_u64(aligned, wet_lat, 0)
    return DryWetAlignment(
        dry_delay_samples=dry_comp.branch_delay,
        wet_delay_samples=wet_comp.branch_delay,
        aligned_latency_samples=aligned,
    )


class DryWetAligner:
    """Stateful phase-aligned dry/wet parallel mixer using bounded ``DelayLine``s."""

    def __init__(
        self,
        channels: int,
        dry_latency_samples: int,
        wet_latency_samples: int,
        alloc: AllocTracker | None = None,
    ) -> None:
        if alloc is not None and not isinstance(alloc, AllocTracker):
            raise RoutingError.invalid_parameter(
                "alloc",
                f"expected AllocTracker or None, got {type(alloc).__name__}",
            )
        alignment = compute_dry_wet_alignment(
            dry_latency_samples, wet_latency_samples
        )
        if alloc is None:
            dry_line = DelayLine.new(channels, alignment.dry_delay_samples)
            wet_line = DelayLine.new(channels, alignment.wet_delay_samples)
        else:
            dry_line = DelayLine.new_tracked(
                channels, alignment.dry_delay_samples, alloc
            )
            try:
                wet_line = DelayLine.new_tracked(
                    channels, alignment.wet_delay_samples, alloc
                )
            except Exception:
                dry_line.release_tracked(alloc)
                raise

        self._alignment: DryWetAlignment = alignment
        self._dry_line: DelayLine = dry_line
        self._wet_line: DelayLine = wet_line

    @classmethod
    def new(
        cls,
        channels: int,
        dry_latency_samples: int,
        wet_latency_samples: int,
    ) -> DryWetAligner:
        """Construct a ``DryWetAligner`` without an external ``AllocTracker``."""
        return cls(
            channels, dry_latency_samples, wet_latency_samples, alloc=None
        )

    @classmethod
    def new_tracked(
        cls,
        channels: int,
        dry_latency_samples: int,
        wet_latency_samples: int,
        alloc: AllocTracker,
    ) -> DryWetAligner:
        """Construct a ``DryWetAligner`` whose delay buffers track in ``alloc``."""
        if not isinstance(alloc, AllocTracker):
            raise RoutingError.invalid_parameter(
                "alloc", f"expected AllocTracker, got {type(alloc).__name__}"
            )
        return cls(
            channels, dry_latency_samples, wet_latency_samples, alloc=alloc
        )

    def alignment(self) -> DryWetAlignment:
        """Computed ``DryWetAlignment`` parameters."""
        return self._alignment

    def reset(self) -> None:
        """Reset both internal delay lines to silence."""
        self._dry_line.reset()
        self._wet_line.reset()

    def mix_blocks(
        self,
        dry: Sequence[Sequence[float]],
        wet: Sequence[Sequence[float]],
        wet_mix: float,
        output: MutableSequence[MutableSequence[float]],
        budget: WorkBudget | None = None,
    ) -> None:
        """Align ``dry`` and ``wet`` multichannel blocks and blend with ``wet_mix``.

        Applies a 1-ULP clamp to ``[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]``
        and FTZ canonicalization so IEEE-754 rounding near boundary amplitudes
        never violates downstream ``DelayLine`` bounds.
        """
        b = resolve_work_budget(budget)
        raw_mix = validate_float_no_bool("wet_mix", wet_mix)
        if raw_mix < 0.0 or raw_mix > 1.0:
            raise RoutingError.invalid_parameter(
                "wet_mix", f"wet_mix must lie in [0.0, 1.0], got {wet_mix}"
            )
        mix = canonicalize_f64("wet_mix", raw_mix, MAX_GAIN)

        channels = self._dry_line.channels()
        dry_seq = validate_sequence_bounds(dry, "channels", MAX_CHANNELS)
        wet_seq = validate_sequence_bounds(wet, "channels", MAX_CHANNELS)
        out_seq = validate_mutable_sequence_bounds(
            output, "channels", MAX_CHANNELS
        )
        if (
            len(dry_seq) != channels
            or len(wet_seq) != channels
            or len(out_seq) != channels
        ):
            raise RoutingError.invalid_parameter(
                "channels",
                f"expected {channels} channels across dry/wet/output",
            )

        dry_chs: list[Sequence[object]] = []
        wet_chs: list[Sequence[object]] = []
        out_chs: list[MutableSequence[object]] = []
        for ch in range(channels):
            dry_chs.append(
                validate_sequence_bounds(
                    dry_seq[ch],
                    "frames",
                    MAX_RENDER_BLOCK_FRAMES,
                    "MAX_RENDER_BLOCK_FRAMES",
                )
            )
            wet_chs.append(
                validate_sequence_bounds(
                    wet_seq[ch],
                    "frames",
                    MAX_RENDER_BLOCK_FRAMES,
                    "MAX_RENDER_BLOCK_FRAMES",
                )
            )
            out_chs.append(
                validate_mutable_sequence_bounds(
                    out_seq[ch],
                    "frames",
                    MAX_RENDER_BLOCK_FRAMES,
                    "MAX_RENDER_BLOCK_FRAMES",
                )
            )

        frames = len(dry_chs[0])
        seen_out_ids: set[int] = set()
        for ch in range(channels):
            oid = id(out_chs[ch])
            if oid in seen_out_ids:
                raise RoutingError.invalid_parameter(
                    "output_blocks", "output channel buffers must not alias"
                )
            seen_out_ids.add(oid)
            if (
                len(dry_chs[ch]) != frames
                or len(wet_chs[ch]) != frames
                or len(out_chs[ch]) != frames
            ):
                raise RoutingError.invalid_parameter(
                    "frames",
                    f"channel {ch} slice length mismatch (expected {frames})",
                )

        per_pass_work = max(frames * channels, 1)
        total_work = per_pass_work * 3
        if total_work > U64_MAX:
            raise RoutingError.arithmetic_overflow("dry/wet total work units")
        b.check_available(total_work)

        if frames == 0:
            b.charge(total_work)
            return

        # Validate all dry and wet inputs first so any error leaves internal
        # ring state and caller `output` completely unmodified.
        for ch in range(channels):
            d_ch = dry_chs[ch]
            w_ch = wet_chs[ch]
            for f in range(frames):
                b.charge(1)
                canonicalize_f64("dry_sample", d_ch[f], MAX_SAMPLE_AMPLITUDE)
                canonicalize_f64("wet_sample", w_ch[f], MAX_SAMPLE_AMPLITUDE)

        dry_tmp: list[list[float]] = [[0.0] * frames for _ in range(channels)]
        wet_tmp: list[list[float]] = [[0.0] * frames for _ in range(channels)]
        self._dry_line.process_block(dry, dry_tmp, b)
        self._wet_line.process_block(wet, wet_tmp, b)

        dry_mix = 1.0 - mix
        for ch in range(channels):
            out_ch = out_chs[ch]
            dt_ch = dry_tmp[ch]
            wt_ch = wet_tmp[ch]
            for f in range(frames):
                mixed = dry_mix * dt_ch[f] + mix * wt_ch[f]
                if not math.isfinite(mixed):
                    raise RoutingError.invalid_parameter(
                        "mixed_sample",
                        f"non-finite mixed output: {mixed}",
                    )
                clamped = max(
                    -MAX_SAMPLE_AMPLITUDE,
                    min(MAX_SAMPLE_AMPLITUDE, mixed),
                )
                out_ch[f] = canonicalize_f64(
                    "mixed_sample", clamped, MAX_SAMPLE_AMPLITUDE
                )
