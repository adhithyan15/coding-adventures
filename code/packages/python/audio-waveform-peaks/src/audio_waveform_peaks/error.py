"""Security bounds, numeric hygiene validators, and fail-closed errors for
``audio_waveform_peaks`` (``AUD07``).

Every public constructor, chunk append, dirty-range update, and LOD query
enforces upfront resource limits, checked integer arithmetic, and FTZ sample
canonicalization:

- **CWE-20 (Improper Input Validation)**: Rejects ``NaN``, ``+/-Inf``,
  ``bool``, strings/byte buffers where numeric sequences are required, and
  samples exceeding ``MAX_SAMPLE_AMPLITUDE``; flushes ``-0.0`` and subnormal
  magnitudes (``|x| < SUBNORMAL_THRESHOLD``) to ``+0.0``.
- **CWE-190 / CWE-191 / CWE-789 (Overflow / Uncontrolled Allocation)**:
  Checked 64-bit integer arithmetic before every index calculation and buffer
  allocation, plus an explicit cumulative ``MAX_ALLOC_BYTES`` (512 MiB) cap.
- **CWE-369 (Divide By Zero)**: Explicit ``PeaksError.zero_division`` on
  zero divisors (``num_buckets == 0``, ``stride == 0``, ``hop_length == 0``,
  ``n_fft == 0``, ``tile_frames == 0``, ``tile_bins == 0``, ``max_width == 0``,
  ``max_height == 0``).
- **CWE-400 / CWE-407 (Resource Exhaustion)**: Strict caps on levels
  (``20``), channels (``16``), source frames (``2^28``), chunk frames
  (``2^20``), tiles (``65_536``), query bins (``16_384``), and work budget
  (``2^28``).
- **CWE-674 / CWE-835 / CWE-1333**: Zero recursion, bounded iterations, and
  zero regular expressions.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

MIN_CHANNELS: int = 1
MAX_CHANNELS: int = 16
MAX_LEVELS: int = 20
MAX_SOURCE_FRAMES: int = 268_435_456
MAX_CHUNK_FRAMES: int = 1_048_576
MAX_TILES: int = 65_536
MAX_QUERY_BINS: int = 16_384
MAX_SAMPLE_AMPLITUDE: float = 1.0e6
MAX_SAMPLE_AMPLITUDE_F32: float = 1.0e6
MAX_WORK_BUDGET: int = 268_435_456
SUBNORMAL_THRESHOLD: float = 1.0e-30
SUBNORMAL_THRESHOLD_F32: float = 1.0e-30
MIN_SAMPLE_RATE_HZ: int = 8_000
MAX_SAMPLE_RATE_HZ: int = 384_000
MAX_ALLOC_BYTES: int = 512 * 1024 * 1024

U64_MAX: int = (1 << 64) - 1
U32_MAX: int = (1 << 32) - 1
F32_MAX: float = 3.4028234663852886e38

WAVEFORM_PEAK_BYTES: int = 12
SPECTROGRAM_CELL_BYTES: int = 16
FLOAT32_BYTES: int = 4
INTEGER_TOLERANCE: float = 1.0e-9


class PeaksError(ValueError):
    """Fail-closed error taxonomy for ``audio_waveform_peaks`` (``AUD07``)."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        reason: str | None = None,
        context: str | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_value: int | None = None,
        requested: int | None = None,
        remaining: int | None = None,
        detail: str | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.context = context
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.requested = requested
        self.remaining = remaining
        self.detail = detail

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> PeaksError:
        """Create an ``InvalidParameter`` error (**CWE-20**)."""
        return cls(
            "InvalidParameter",
            f"invalid parameter '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def zero_division(cls, context: str) -> PeaksError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"zero divisor in {context}",
            context=context,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> PeaksError:
        """Create an ``ArithmeticOverflow`` error (**CWE-190 / CWE-191**)."""
        return cls(
            "ArithmeticOverflow",
            f"arithmetic overflow during {context}",
            context=context,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> PeaksError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-789**)."""
        return cls(
            "LimitExceeded",
            f"{limit} exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def out_of_bounds(cls, context: str) -> PeaksError:
        """Create an ``OutOfBounds`` error (**CWE-20**)."""
        return cls(
            "OutOfBounds",
            f"out-of-bounds access in {context}",
            context=context,
        )

    @classmethod
    def work_budget_exhausted(
        cls, requested: int, remaining: int
    ) -> PeaksError:
        """Create a ``WorkBudgetExhausted`` error (**CWE-400 / CWE-407**)."""
        return cls(
            "WorkBudgetExhausted",
            (
                f"work budget exhausted: requested {requested} units "
                f"with {remaining} remaining"
            ),
            requested=requested,
            remaining=remaining,
        )

    @classmethod
    def stft_failure(cls, message: str) -> PeaksError:
        """Create an ``StftFailure`` error."""
        return cls(
            "StftFailure",
            f"STFT computation failed: {message}",
            detail=message,
        )

    @classmethod
    def pcm_failure(cls, message: str) -> PeaksError:
        """Create a ``PcmFailure`` error."""
        return cls(
            "PcmFailure",
            f"PCM audio conversion failed: {message}",
            detail=message,
        )


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an integer while rejecting ``bool`` (**CWE-20**)."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise PeaksError.invalid_parameter(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def validate_u64(field: str, value: object) -> int:
    """Validate an unsigned 64-bit integer in ``[0, 2^64 - 1]``."""
    v = validate_int_no_bool(field, value)
    if v < 0:
        raise PeaksError.invalid_parameter(field, "must be >= 0")
    if v > U64_MAX:
        raise PeaksError.arithmetic_overflow(field)
    return v


def validate_float_no_bool(field: str, value: object) -> float:
    """Validate a finite numeric scalar while rejecting ``bool`` (**CWE-20**)."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise PeaksError.invalid_parameter(
            field, f"must be a finite number, got {type(value).__name__}"
        )
    try:
        fx = float(value)
    except OverflowError as exc:
        raise PeaksError.invalid_parameter(
            field, "value overflows float range"
        ) from exc
    if not math.isfinite(fx):
        raise PeaksError.invalid_parameter(field, f"must be finite, got {fx}")
    return fx


def validate_sequence_bounds(
    seq: object,
    field: str,
    max_len: int,
    *,
    limit_name: str | None = None,
) -> Sequence[object]:
    """Validate sequence type (rejecting strings/byte buffers) & max length.

    Performs type and ``len`` checks upfront before any ``list(...)``
    materialization or iteration (**CWE-20 / CWE-400**).
    """
    if isinstance(seq, (str, bytes, bytearray, memoryview)) or not isinstance(
        seq, Sequence
    ):
        raise PeaksError.invalid_parameter(
            field, f"must be a sequence, got {type(seq).__name__}"
        )
    try:
        seq_len = len(seq)
    except OverflowError as exc:
        raise PeaksError.limit_exceeded(
            limit_name or field, max_len + 1, max_len
        ) from exc
    if seq_len > max_len:
        raise PeaksError.limit_exceeded(
            limit_name or field, seq_len, max_len
        )
    return seq


def flush_ftz_f32(x: object) -> float:
    """Flush ``-0.0`` and subnormals (``|x| < SUBNORMAL_THRESHOLD_F32``) to ``+0.0``."""
    fx = validate_float_no_bool("sample", x)
    if abs(fx) > F32_MAX:
        raise PeaksError.invalid_parameter(
            "sample", f"value {fx} overflows f32 range"
        )
    if fx == 0.0 or abs(fx) < SUBNORMAL_THRESHOLD_F32:
        return 0.0
    return fx


def canonicalize_sample_f32(field: str, x: object) -> float:
    """Validate and canonicalize an ``f32`` audio sample.

    Rejects ``bool``, non-numeric values, ``NaN``, ``+/-Inf``, and
    ``|x| > MAX_SAMPLE_AMPLITUDE_F32``, flushing ``-0.0`` and
    ``|x| < 1.0e-30`` to ``+0.0``.
    """
    fx = validate_float_no_bool(field, x)
    if abs(fx) > MAX_SAMPLE_AMPLITUDE_F32:
        raise PeaksError.invalid_parameter(
            field,
            (
                f"amplitude |{fx}| exceeds MAX_SAMPLE_AMPLITUDE "
                f"({MAX_SAMPLE_AMPLITUDE_F32})"
            ),
        )
    if fx == 0.0 or abs(fx) < SUBNORMAL_THRESHOLD_F32:
        return 0.0
    return fx


def canonicalize_sample_f64_to_f32(field: str, x: object) -> float:
    """Validate an ``f64`` sample against ``MAX_SAMPLE_AMPLITUDE`` and FTZ."""
    fx = validate_float_no_bool(field, x)
    if abs(fx) > MAX_SAMPLE_AMPLITUDE:
        raise PeaksError.invalid_parameter(
            field,
            (
                f"amplitude |{fx}| exceeds MAX_SAMPLE_AMPLITUDE "
                f"({MAX_SAMPLE_AMPLITUDE})"
            ),
        )
    if fx == 0.0 or abs(fx) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fx


def validate_channel_count(channels: object) -> int:
    """Validate a channel count in ``[MIN_CHANNELS, MAX_CHANNELS]`` (``1..=16``)."""
    ch = validate_int_no_bool("channels", channels)
    if ch < MIN_CHANNELS:
        raise PeaksError.invalid_parameter(
            "channels", "channel count must be >= 1"
        )
    if ch > MAX_CHANNELS:
        raise PeaksError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    return ch


def validate_sample_rate(sample_rate_hz: object) -> int:
    """Validate sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    sr = validate_int_no_bool("sample_rate_hz", sample_rate_hz)
    if sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise PeaksError.invalid_parameter(
            "sample_rate_hz",
            (
                f"{sr} Hz out of range "
                f"[{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]"
            ),
        )
    return sr


def checked_alloc_count(
    count: object, elem_size: object, context: str
) -> int:
    """Verify byte budget for ``count`` elements of ``elem_size`` bytes."""
    cnt = validate_u64(context, count)
    esz = validate_u64(context, elem_size)
    total_bytes = cnt * esz
    if total_bytes > U64_MAX:
        raise PeaksError.arithmetic_overflow(context)
    if total_bytes > MAX_ALLOC_BYTES:
        raise PeaksError.limit_exceeded(
            "MAX_ALLOC_BYTES", total_bytes, MAX_ALLOC_BYTES
        )
    return cnt
