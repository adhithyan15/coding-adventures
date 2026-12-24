"""Security bounds, numeric hygiene validators, allocation tracking, and
fail-closed errors for ``audio_routing_graph`` (``AUD08``).

Every graph mutation, PDC solver call, delay-line buffer, and automation lane
enforces upfront resource limits, checked unsigned 64-bit integer arithmetic,
strict non-``bool`` type validation, and Flush-to-Zero (FTZ) floating-point
canonicalization:

- **CWE-20 (Improper Input Validation)**: Rejects ``bool`` where numbers are
  expected, rejects ``NaN``/``±Inf`` and out-of-range magnitudes, rejects
  ``(str, bytes, bytearray, memoryview)`` where numeric/port sequences are
  expected, and flushes ``-0.0`` and subnormals (``|x| < SUBNORMAL_THRESHOLD``)
  to canonical ``+0.0``.
- **CWE-190 / CWE-191 / CWE-789 (Overflow / Uncontrolled Allocation)**:
  Checked ``U64`` arithmetic before every latency sum, index calculation, and
  tracked memory reservation bounded by ``MAX_ALLOC_BYTES``.
- **CWE-369 (Divide By Zero)**: Explicit ``RoutingError.zero_division`` on
  zero-span automation intervals.
- **CWE-400 / CWE-407 (Resource Exhaustion)**: Strict caps on nodes (``512``),
  edges (``4096``), ports per node (``64``), channels (``16``), latency samples
  (``1_048_576``), automation points (``65_536``), block frames (``65_536``),
  Bezier iterations (``64``), and ``WorkBudget`` (``2^28``).
- **CWE-674 / CWE-835 / CWE-1333**: Zero recursion, strictly bounded loops,
  and zero regular expressions.
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence

MAX_NODES: int = 512
MAX_EDGES: int = 4096
MAX_PORTS_PER_NODE: int = 64
MIN_CHANNELS: int = 1
MAX_CHANNELS: int = 16
MAX_LATENCY_SAMPLES: int = 1_048_576
MAX_AUTOMATION_POINTS: int = 65_536
MAX_RENDER_BLOCK_FRAMES: int = 65_536
MAX_BEZIER_ITERATIONS: int = 64
MAX_WORK_BUDGET: int = 268_435_456
MAX_ALLOC_BYTES: int = 134_217_728
MAX_SAMPLE_AMPLITUDE: float = 1.0e6
MAX_AUTOMATION_VALUE: float = 1.0e6
MAX_GAIN: float = 16.0
SUBNORMAL_THRESHOLD: float = 1.0e-30
MAX_LABEL_BYTES: int = 64

U32_MAX: int = (1 << 32) - 1
U64_MAX: int = (1 << 64) - 1


class RoutingError(ValueError):
    """Fail-closed error taxonomy for ``audio_routing_graph`` (``AUD08``).

    Every variant carries structured attributes (``kind``, ``field``,
    ``limit``, ``actual``, ``max``, ``source``, ``target``, etc.) so callers
    and tests can inspect exact failure reasons without fragile string parsing.
    """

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
        source: int | None = None,
        source_port: int | None = None,
        target: int | None = None,
        target_port: int | None = None,
        entity_kind: str | None = None,
        entity_id: int | None = None,
        requested: int | None = None,
        remaining: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.context = context
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.source = source
        self.source_port = source_port
        self.target = target
        self.target_port = target_port
        self.entity_kind = entity_kind
        self.entity_id = entity_id
        self.requested = requested
        self.remaining = remaining

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> RoutingError:
        """Create an ``InvalidParameter`` error (**CWE-20**)."""
        return cls(
            "InvalidParameter",
            f"invalid parameter `{field}`: {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def zero_division(cls, field: str) -> RoutingError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"zero division in `{field}`",
            field=field,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> RoutingError:
        """Create an ``ArithmeticOverflow`` error (**CWE-190 / CWE-191**)."""
        return cls(
            "ArithmeticOverflow",
            f"checked arithmetic overflow in {context}",
            context=context,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> RoutingError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-789**)."""
        return cls(
            "LimitExceeded",
            f"{limit} exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def out_of_bounds(cls, context: str) -> RoutingError:
        """Create an ``OutOfBounds`` error."""
        return cls(
            "OutOfBounds",
            f"out-of-bounds value in {context}",
            context=context,
        )

    @classmethod
    def cycle_detected(cls, source: int, target: int) -> RoutingError:
        """Create a ``CycleDetected`` error (**CWE-674 / CWE-835**)."""
        return cls(
            "CycleDetected",
            f"routing cycle detected between node {source} and node {target}",
            source=source,
            target=target,
        )

    @classmethod
    def duplicate_edge(
        cls,
        source: int,
        source_port: int,
        target: int,
        target_port: int,
    ) -> RoutingError:
        """Create a ``DuplicateEdge`` error."""
        return cls(
            "DuplicateEdge",
            (
                f"duplicate edge {source}:{source_port} -> "
                f"{target}:{target_port}"
            ),
            source=source,
            source_port=source_port,
            target=target,
            target_port=target_port,
        )

    @classmethod
    def port_mismatch(cls, reason: str) -> RoutingError:
        """Create a ``PortMismatch`` error."""
        return cls(
            "PortMismatch",
            f"port mismatch: {reason}",
            reason=reason,
        )

    @classmethod
    def not_found(cls, kind: str, entity_id: int) -> RoutingError:
        """Create a ``NotFound`` error."""
        return cls(
            "NotFound",
            f"{kind} {entity_id} not found",
            entity_kind=kind,
            entity_id=entity_id,
        )

    @classmethod
    def work_budget_exhausted(
        cls, requested: int, remaining: int
    ) -> RoutingError:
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


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an integer while rejecting ``bool`` (since ``bool <: int``)."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise RoutingError.invalid_parameter(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def validate_u64(field: str, value: object) -> int:
    """Validate an unsigned 64-bit integer in ``[0, 2^64 - 1]``."""
    v = validate_int_no_bool(field, value)
    if v < 0:
        raise RoutingError.invalid_parameter(field, "must be >= 0")
    if v > U64_MAX:
        raise RoutingError.arithmetic_overflow(field)
    return v


def validate_u32(field: str, value: object) -> int:
    """Validate an unsigned 32-bit integer in ``[0, 2^32 - 1]``."""
    v = validate_int_no_bool(field, value)
    if v < 0:
        raise RoutingError.invalid_parameter(field, "must be >= 0")
    if v > U32_MAX:
        raise RoutingError.arithmetic_overflow(field)
    return v


def validate_label(field: str, label: object) -> str:
    """Validate a UTF-8 node or port label with byte length in ``1..=64``."""
    if not isinstance(label, str):
        raise RoutingError.invalid_parameter(
            field, f"must be a str, got {type(label).__name__}"
        )
    try:
        encoded = label.encode("utf-8")
    except UnicodeEncodeError as exc:
        raise RoutingError.invalid_parameter(
            field, f"invalid UTF-8 label: {exc}"
        ) from exc
    if len(encoded) == 0 or len(encoded) > MAX_LABEL_BYTES:
        raise RoutingError.invalid_parameter(
            field, f"label length must be in 1..={MAX_LABEL_BYTES} UTF-8 bytes"
        )
    return label


def validate_sequence_bounds(
    seq: object,
    field: str,
    max_len: int,
    limit_name: str | None = None,
) -> Sequence[object]:
    """Validate sequence type (rejecting strings/byte buffers) & length upfront.

    Checks type and length **before** any ``list(...)`` / ``tuple(...)``
    materialization so hostile oversized or string-like inputs fail closed in
    ``O(1)`` (**CWE-20 / CWE-400**).
    """
    if isinstance(seq, (str, bytes, bytearray, memoryview)) or not isinstance(
        seq, Sequence
    ):
        raise RoutingError.invalid_parameter(
            field, f"must be a sequence, got {type(seq).__name__}"
        )
    if len(seq) > max_len:
        raise RoutingError.limit_exceeded(
            limit_name if limit_name is not None else field,
            len(seq),
            max_len,
        )
    return seq


def validate_mutable_sequence_bounds(
    seq: object,
    field: str,
    max_len: int,
    limit_name: str | None = None,
) -> MutableSequence[object]:
    """Validate mutable sequence type (rejecting ``bytearray``) & length upfront."""
    if isinstance(seq, (str, bytes, bytearray, memoryview)) or not isinstance(
        seq, MutableSequence
    ):
        raise RoutingError.invalid_parameter(
            field, f"must be a mutable sequence, got {type(seq).__name__}"
        )
    if len(seq) > max_len:
        raise RoutingError.limit_exceeded(
            limit_name if limit_name is not None else field,
            len(seq),
            max_len,
        )
    return seq


def validate_float_no_bool(field: str, value: object) -> float:
    """Validate a finite numeric scalar while rejecting ``bool`` (**CWE-20**)."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise RoutingError.invalid_parameter(
            field, f"must be finite float, got {type(value).__name__}"
        )
    try:
        fx = float(value)
    except OverflowError as exc:
        raise RoutingError.invalid_parameter(
            field, "float value overflows IEEE 754 binary64"
        ) from exc
    if not math.isfinite(fx):
        raise RoutingError.invalid_parameter(field, f"must be finite, got {fx}")
    return fx


def flush_ftz_f64(value: object, field: str = "value") -> float:
    """Flush ``-0.0`` and subnormals (``|x| < SUBNORMAL_THRESHOLD``) to ``+0.0``.

    Rejects ``bool``, non-numeric types, ``NaN``, and ``±Inf`` (**CWE-20**).
    """
    fx = validate_float_no_bool(field, value)
    if fx == 0.0 or abs(fx) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fx


def canonicalize_f64(field: str, value: object, max_abs: float) -> float:
    """Validate a finite float against ``|value| <= max_abs`` and apply FTZ."""
    fx = flush_ftz_f64(value, field=field)
    if abs(fx) > max_abs:
        raise RoutingError.invalid_parameter(
            field, f"magnitude |{fx}| exceeds limit {max_abs}"
        )
    return fx


def validate_channel_count(channels: object) -> int:
    """Validate channel count within ``[MIN_CHANNELS, MAX_CHANNELS]``."""
    ch = validate_int_no_bool("channels", channels)
    if ch < MIN_CHANNELS:
        raise RoutingError.invalid_parameter(
            "channels", "channel count must be >= 1"
        )
    if ch > MAX_CHANNELS:
        raise RoutingError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    return ch


def checked_alloc_bytes(
    count: object, elem_size: object, context: str = "allocation"
) -> int:
    """Compute ``count * elem_size`` with overflow & ``MAX_ALLOC_BYTES`` checks."""
    c = validate_int_no_bool("count", count)
    es = validate_int_no_bool("elem_size", elem_size)
    if c < 0 or es < 0:
        raise RoutingError.arithmetic_overflow(context)
    total = c * es
    if total > U64_MAX:
        raise RoutingError.arithmetic_overflow(context)
    if total > MAX_ALLOC_BYTES:
        raise RoutingError.limit_exceeded(
            "MAX_ALLOC_BYTES", total, MAX_ALLOC_BYTES
        )
    return total


class AllocTracker:
    """Cumulative tracked byte counter bounded by ``MAX_ALLOC_BYTES`` (128 MiB).

    Tracks bytes reserved across routing graphs, delay lines, and automation
    lanes so aggregate memory stays strictly within the security cap (**CWE-789**).
    """

    __slots__ = ("_allocated_bytes",)

    def __init__(self) -> None:
        self._allocated_bytes: int = 0

    def allocated_bytes(self) -> int:
        """Total bytes currently reserved under this tracker."""
        return self._allocated_bytes

    def remaining_bytes(self) -> int:
        """Remaining bytes available before ``MAX_ALLOC_BYTES``."""
        return max(0, MAX_ALLOC_BYTES - self._allocated_bytes)

    def check_reserve(self, byte_count: object) -> int:
        """Verify upfront that ``byte_count`` fits within ``MAX_ALLOC_BYTES``."""
        b = validate_u64("bytes", byte_count)
        nxt = self._allocated_bytes + b
        if nxt > U64_MAX:
            raise RoutingError.arithmetic_overflow("cumulative allocation bytes")
        if nxt > MAX_ALLOC_BYTES:
            raise RoutingError.limit_exceeded(
                "MAX_ALLOC_BYTES", nxt, MAX_ALLOC_BYTES
            )
        return nxt

    def reserve(self, byte_count: object) -> None:
        """Reserve ``byte_count`` bytes atomically, failing closed on cap."""
        nxt = self.check_reserve(byte_count)
        self._allocated_bytes = nxt

    def release(self, byte_count: object) -> None:
        """Release previously reserved bytes (saturating at zero)."""
        b = validate_u64("bytes", byte_count)
        self._allocated_bytes = max(0, self._allocated_bytes - b)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, AllocTracker):
            return NotImplemented
        return self._allocated_bytes == other._allocated_bytes

    def __repr__(self) -> str:
        return f"AllocTracker(allocated_bytes={self._allocated_bytes})"
