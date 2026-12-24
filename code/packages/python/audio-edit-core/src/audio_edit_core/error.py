"""Security bounds, numeric hygiene validators, and fail-closed errors (AUD01).

Every public constructor, edit operation, render call, and export routine in
``audio_edit_core`` routes through these validators so hostile inputs (``bool``,
``NaN``, ``+/-Inf``, ``-0.0``, subnormals, huge integers, zero-length ranges,
and oversized capacities) fail closed before any allocation or mutation:

- **CWE-20 (Improper Input Validation)**: Non-finite floats, booleans masquerading
  as integers/floats, negative zero ``-0.0``, subnormal magnitudes
  (``|x| < SUBNORMAL_THRESHOLD``), out-of-range sample rates, and zero-length
  operations fail closed.
- **CWE-190 / CWE-191 (Integer Overflow / Underflow)**: Checked ``u64`` bounds on
  every frame offset, length, and slice calculation.
- **CWE-400 (Resource Exhaustion)**: Strict caps on channels (``16``), buffers
  (``4096``), pieces (``65536``), total frames (``2^28``), undo depth (``256``),
  crossfade length (``1,048,576``), snap search window (``16,384``), and render
  frame count (``1,048,576``).
- **CWE-674 (Uncontrolled Recursion)**: Crossfade/fade nesting is capped at
  ``MAX_XFADE_DEPTH`` (``32``) and all tree operations execute iteratively.
"""

from __future__ import annotations

import math

MIN_CHANNELS: int = 1
"""Minimum supported audio channel count (``1``)."""

MAX_CHANNELS: int = 16
"""Maximum supported audio channel count (**CWE-400**: ``16``)."""

MAX_BUFFERS: int = 4_096
"""Maximum immutable backing audio buffers in a document (**CWE-400**: ``4096``)."""

MAX_PIECES: int = 65_536
"""Maximum piece nodes in an ``AudioDocument`` piece table (**CWE-400**: ``65536``)."""

MAX_TOTAL_FRAMES: int = 268_435_456
"""Maximum total timeline frames in a document (**CWE-400**: ``2^28``)."""

MAX_UNDO_DEPTH: int = 256
"""Maximum undo history depth before oldest-entry eviction (**CWE-400**: ``256``)."""

MAX_XFADE_FRAMES: int = 1_048_576
"""Maximum crossfade or fade length in frames (**CWE-400**: ``1,048,576``)."""

MAX_SNAP_WINDOW: int = 16_384
"""Maximum half-window radius for zero-crossing search (**CWE-400**: ``16,384``)."""

MAX_RENDER_FRAMES: int = 1_048_576
"""Maximum frames returned by a single ``render_range`` or export call (**CWE-400**)."""

MAX_XFADE_DEPTH: int = 32
"""Maximum nesting depth of ``CrossfadePiece`` nodes (**CWE-674**: ``32``)."""

MAX_RENDER_WORK_FRAMES: int = MAX_RENDER_FRAMES * 16
"""Maximum total frame evaluations in one render call (**CWE-400 / CWE-407**)."""

MAX_SAMPLE_AMPLITUDE: float = 1.0e6
"""Maximum absolute sample amplitude accepted by ``AudioSource`` (**CWE-20**)."""

MIN_SAMPLE_RATE_HZ: int = 8_000
"""Minimum supported integer audio sample rate in Hertz (**CWE-20**: ``8,000`` Hz)."""

MAX_SAMPLE_RATE_HZ: int = 384_000
"""Maximum supported integer audio sample rate in Hz (**CWE-400**: ``384,000`` Hz)."""

MAX_GAIN: float = 16.0
"""Maximum magnitude allowed for linear piece gain (``[0.0, 16.0]``, **CWE-20**)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-Zero (FTZ) canonicalization threshold (**CWE-20**)."""

U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
"""Maximum unsigned 64-bit integer for exact-domain Warrant bounds."""


class EditError(ValueError):
    """Fail-closed error taxonomy for ``audio_edit_core`` (AUD01)."""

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
        entity: str | None = None,
        entity_id: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.context = context
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.entity = entity
        self.id = entity_id

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> EditError:
        """Create an ``InvalidParameter`` error (**CWE-20**)."""
        return cls(
            "InvalidParameter",
            f"invalid parameter '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> EditError:
        """Create an ``ArithmeticOverflow`` error (**CWE-190 / CWE-191**)."""
        return cls(
            "ArithmeticOverflow",
            f"arithmetic overflow during {context}",
            context=context,
        )

    @classmethod
    def limit_exceeded(cls, limit: str, actual: int, max_value: int) -> EditError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-674**)."""
        return cls(
            "LimitExceeded",
            f"{limit} exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def out_of_bounds(cls, context: str) -> EditError:
        """Create an ``OutOfBounds`` error (**CWE-20**)."""
        return cls(
            "OutOfBounds",
            f"out-of-bounds frame range in {context}",
            context=context,
        )

    @classmethod
    def not_found(cls, entity: str, entity_id: int) -> EditError:
        """Create a ``NotFound`` error."""
        return cls(
            "NotFound",
            f"{entity} with id {entity_id} not found",
            entity=entity,
            entity_id=entity_id,
        )

    @classmethod
    def empty_undo_stack(cls) -> EditError:
        """Create an ``EmptyUndoStack`` error."""
        return cls("EmptyUndoStack", "cannot undo: undo stack is empty")

    @classmethod
    def empty_redo_stack(cls) -> EditError:
        """Create an ``EmptyRedoStack`` error."""
        return cls("EmptyRedoStack", "cannot redo: redo stack is empty")

    @classmethod
    def pcm_export_error(cls, msg: str) -> EditError:
        """Create a ``PcmExportError`` error."""
        return cls("PcmExportError", f"PCM WAV export failed: {msg}")


def _safe_repr(value: object) -> str:
    """Bounded O(1) string representation for error messages."""
    if isinstance(value, bool):
        return repr(value)
    if isinstance(value, int):
        if value < -1_000_000 or value > 1_000_000:
            return "<out-of-range int>"
        return str(value)
    if isinstance(value, float):
        return repr(value)
    return f"<{type(value).__name__}>"


def validate_u64(value: object, context: str, *, field: str | None = None) -> int:
    """Validate an unsigned 64-bit integer, rejecting ``bool`` and non-``int``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise EditError.invalid_parameter(
            field or context, f"must be an integer, got {_safe_repr(value)}"
        )
    if value < 0 or value > U64_MAX:
        raise EditError.arithmetic_overflow(context)
    return value


def validate_signed_int(value: object, field: str) -> int:
    """Validate a signed integer parameter, rejecting ``bool`` and non-``int``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise EditError.invalid_parameter(
            field, f"must be an integer, got {_safe_repr(value)}"
        )
    return value


def canonicalize_sample(field: str, x: object) -> float:
    """Validate finite numeric sample/gain; flush ``-0.0`` and subnormals to ``+0.0``.

    Rejects ``bool``, non-numeric values, ``NaN``, and ``+/-Inf`` (**CWE-20**).
    """
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise EditError.invalid_parameter(
            field, f"must be a finite float, got {_safe_repr(x)}"
        )
    try:
        fx = float(x)
    except OverflowError as exc:
        raise EditError.invalid_parameter(
            field, f"must be finite, got {_safe_repr(x)}"
        ) from exc
    if not math.isfinite(fx):
        raise EditError.invalid_parameter(field, f"must be finite, got {fx}")
    if fx == 0.0 or abs(fx) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fx


def validate_sample_rate(sample_rate_hz: object) -> int:
    """Validate integer sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    if isinstance(sample_rate_hz, bool) or not isinstance(sample_rate_hz, int):
        raise EditError.invalid_parameter(
            "sample_rate_hz",
            f"must be an integer in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}], "
            f"got {_safe_repr(sample_rate_hz)}",
        )
    if sample_rate_hz < MIN_SAMPLE_RATE_HZ or sample_rate_hz > MAX_SAMPLE_RATE_HZ:
        raise EditError.invalid_parameter(
            "sample_rate_hz",
            f"{sample_rate_hz} Hz out of range "
            f"[{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return sample_rate_hz


def validate_channel_count(channel_count: object) -> int:
    """Validate channel count in ``[MIN_CHANNELS, MAX_CHANNELS]`` (``[1, 16]``)."""
    if isinstance(channel_count, bool) or not isinstance(channel_count, int):
        raise EditError.invalid_parameter(
            "channel_count",
            f"must be an integer, got {_safe_repr(channel_count)}",
        )
    if channel_count < MIN_CHANNELS:
        raise EditError.invalid_parameter("channel_count", "must be at least 1")
    if channel_count > MAX_CHANNELS:
        raise EditError.limit_exceeded("MAX_CHANNELS", channel_count, MAX_CHANNELS)
    return channel_count


def validate_gain(gain: object) -> float:
    """Validate linear gain in ``[0.0, MAX_GAIN]`` and canonicalize subnormals."""
    clean = canonicalize_sample("gain", gain)
    if clean < 0.0 or clean > MAX_GAIN:
        raise EditError.invalid_parameter(
            "gain", f"{clean} out of range [0.0, {MAX_GAIN}]"
        )
    return clean
