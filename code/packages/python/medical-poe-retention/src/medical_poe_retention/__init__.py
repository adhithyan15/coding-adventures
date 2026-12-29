"""Explicit rehearsal populations and fail-closed clinical-negative retention.

The core owns no random source. A caller passes two narrow callbacks and records
their seed/implementation alongside the returned order. This is a portable
reference implementation, not a NumPy-order-compatible historical resume tool.
"""

from collections import deque
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from fractions import Fraction
from math import isfinite

_POPULATIONS = ("old_all", "fresh_all", "old_clinical", "fresh_clinical")
_MAX_DRAWS = 2_000_000


@dataclass(frozen=True)
class NegativeCount:
    """One aligned set of genuinely empty gold notes, counted once per note."""

    notes: int
    false_positives: int

    def __post_init__(self):
        if (
            type(self.notes) is not int
            or type(self.false_positives) is not int
            or not 0 <= self.false_positives <= self.notes <= _MAX_DRAWS
        ):
            raise ValueError("invalid negative population counts")

    @property
    def rate(self) -> float | None:
        return self.false_positives / self.notes if self.notes else None


def retained(
    current_f1: float,
    parent_f1: float,
    current: Mapping[str, NegativeCount],
    parent: Mapping[str, NegativeCount],
) -> bool:
    """All four negative populations and positive F1 must retain performance.

    Fraction arithmetic matters at the one-percentage-point boundary: it cannot
    turn a mathematically exact limit into a floating-point false rejection.
    Callers separately bind these counts to the same source/model populations.
    """
    if any(
        type(v) not in (int, float) or not isfinite(v) or not 0 <= v <= 1
        for v in (current_f1, parent_f1)
    ):
        raise ValueError("invalid positive F1")
    if (
        not isinstance(current, Mapping)
        or not isinstance(parent, Mapping)
        or len(current) != 4
        or len(parent) != 4
        or set(current) != set(_POPULATIONS)
        or set(parent) != set(_POPULATIONS)
        or any(not isinstance(m[k], NegativeCount) for m in (current, parent) for k in _POPULATIONS)
    ):
        raise ValueError("missing or invalid required negative populations")
    if current_f1 < parent_f1 - 0.01:
        return False
    for name in _POPULATIONS:
        actual, previous = current[name], parent[name]
        if not actual.notes or actual.notes != previous.notes:
            return False
        if Fraction(actual.false_positives, actual.notes) > Fraction(
            previous.false_positives, previous.notes
        ) + Fraction(1, 100):
            return False
    return True


@dataclass(frozen=True)
class Plan:
    """Immutable real draws; alignment repeats never become new unique rows."""

    order: tuple[int, ...]
    coverage_step: int
    alignment_repeats: int
    pool_sizes: tuple[int, ...]
    tail_draws: tuple[int, ...]


def _permutation(population: tuple[int, ...], callback: Callable) -> list[int]:
    values = callback(population)
    if (
        not isinstance(values, (list, tuple))
        or len(values) != len(population)
        or any(type(v) is not int for v in values)
        or set(values) != set(population)
    ):
        raise ValueError("permutation callback omitted, repeated or invented rows")
    return list(values)


def plan(
    old: Sequence[bool],
    new: Sequence[bool],
    permutation: Callable[[tuple[int, ...]], Sequence[int]],
    repeated_draws: Callable[[tuple[int, ...], int], Sequence[int]],
    *,
    steps: int = 8000,
    batch_size: int = 32,
) -> Plan:
    """Full coverage, then two old-positive batches and one of each other pool.

    Example: 50,000 rows do not divide by32. A permutation first covers every
    row. Sixteen explicitly reported repeated draws finish that batch; only then
    does the five-batch rehearsal pattern start. Every slot is a real example.
    Callbacks are trusted caller capabilities, not a sandbox. Their returned
    values are validated once and bad output fails instead of being retried.
    """
    if (
        not callable(permutation)
        or not callable(repeated_draws)
        or type(steps) is not int
        or steps < 1
        or type(batch_size) is not int
        or not 1 <= batch_size <= 128
        or steps * batch_size > _MAX_DRAWS
        or not isinstance(old, (list, tuple))
        or not isinstance(new, (list, tuple))
        or not 1 <= len(old) + len(new) <= steps * batch_size
        or any(type(v) is not bool for v in (*old, *new))
    ):
        raise ValueError("invalid rehearsal population or allocation budget")
    cut = len(old)
    pools = (
        tuple(i for i, positive in enumerate(old) if positive),
        tuple(i for i, positive in enumerate(old) if not positive),
        tuple(cut + i for i, positive in enumerate(new) if positive),
        tuple(cut + i for i, positive in enumerate(new) if not positive),
    )
    if any(not pool for pool in pools):
        raise ValueError("all four positive/negative populations are required")
    population = tuple(range(cut + len(new)))
    order = _permutation(population, permutation)
    padding = (-len(order)) % batch_size
    repeats = repeated_draws(population, padding)
    if (
        not isinstance(repeats, (list, tuple))
        or len(repeats) != padding
        or any(type(v) is not int or not 0 <= v < len(population) for v in repeats)
    ):
        raise ValueError("invalid alignment repeat draws")
    order.extend(repeats)
    coverage_step = len(order) // batch_size
    buffers = tuple(deque() for _ in pools)
    counts = [0] * 4
    batch = 0
    while len(order) < steps * batch_size:
        which = (0, 0, 1, 2, 3)[batch % 5]
        while len(buffers[which]) < batch_size:
            buffers[which].extend(_permutation(pools[which], permutation))
        order.extend(buffers[which].popleft() for _ in range(batch_size))
        counts[which] += batch_size
        batch += 1
    return Plan(tuple(order), coverage_step, padding, tuple(map(len, pools)), tuple(counts))
