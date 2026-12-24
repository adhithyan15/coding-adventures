"""Bounded non-rollback work-budget accounting for ``audio_routing_graph`` (``AUD08``).

All graph traversals, topological sorts, PDC solves, delay-line block
operations, and automation evaluations take a direct ``WorkBudget`` reference:

1. Callers check upfront capacity via :meth:`WorkBudget.check_available` before
   starting scans or allocations.
2. Inner loops charge :meth:`WorkBudget.charge` directly on the caller's
   ``WorkBudget`` instance.
3. Spent work is **never** rolled back on error, and **any** exhaustion
   (whether in ``check_available`` or ``charge``) zeroes ``_remaining = 0``
   before raising ``WorkBudgetExhausted`` (**CWE-400 / CWE-407**).
"""

from __future__ import annotations

from audio_routing_graph.error import (
    MAX_WORK_BUDGET,
    U64_MAX,
    RoutingError,
    validate_int_no_bool,
)


class WorkBudget:
    """Explicit bounded work counter (``0 <= limit <= MAX_WORK_BUDGET``).

    ``WorkBudget`` enforces strict non-``bool`` integer validation on both
    ``limit`` and ``units``, rejects negative values and limits exceeding
    ``MAX_WORK_BUDGET``, and permanently zeroes ``_remaining = 0`` whenever
    either :meth:`check_available` or :meth:`charge` observes exhaustion.
    """

    __slots__ = ("_limit", "_remaining")

    def __init__(self, limit: int = MAX_WORK_BUDGET) -> None:
        lim = validate_int_no_bool("limit", limit)
        if lim < 0:
            raise RoutingError.invalid_parameter(
                "limit", "work budget limit must be >= 0"
            )
        if lim > MAX_WORK_BUDGET:
            raise RoutingError.limit_exceeded(
                "MAX_WORK_BUDGET", lim, MAX_WORK_BUDGET
            )
        self._limit: int = lim
        self._remaining: int = lim

    @classmethod
    def new(cls, limit: int) -> WorkBudget:
        """Construct a ``WorkBudget`` with ``limit`` in ``0..=MAX_WORK_BUDGET``."""
        return cls(limit)

    @classmethod
    def default_max(cls) -> WorkBudget:
        """Construct a ``WorkBudget`` initialized to ``MAX_WORK_BUDGET``."""
        return cls(MAX_WORK_BUDGET)

    def limit(self) -> int:
        """Configured budget ceiling."""
        return self._limit

    def remaining(self) -> int:
        """Remaining uncharged work units."""
        return self._remaining

    def spent(self) -> int:
        """Work units permanently charged (or forfeited on exhaustion) so far."""
        return self._limit - self._remaining

    def check_available(self, needed: int) -> None:
        """Verify upfront that at least ``needed`` units remain.

        If ``needed > self._remaining``, zeroes ``self._remaining = 0`` before
        raising so a failed probe cannot be retried with smaller workloads.
        """
        n = validate_int_no_bool("needed", needed)
        if n < 0:
            raise RoutingError.invalid_parameter(
                "needed", "work budget units must be >= 0"
            )
        if n > self._remaining:
            rem = self._remaining
            self._remaining = 0
            if n > U64_MAX:
                raise RoutingError.arithmetic_overflow("needed")
            raise RoutingError.work_budget_exhausted(n, rem)

    def charge(self, units: int) -> None:
        """Permanently deduct ``units`` from the remaining budget.

        If ``units > self._remaining``, zeroes ``self._remaining = 0`` before
        raising ``WorkBudgetExhausted``.
        """
        u = validate_int_no_bool("units", units)
        if u < 0:
            raise RoutingError.invalid_parameter(
                "units", "work budget units must be >= 0"
            )
        if u > self._remaining:
            rem = self._remaining
            self._remaining = 0
            if u > U64_MAX:
                raise RoutingError.arithmetic_overflow("units")
            raise RoutingError.work_budget_exhausted(u, rem)
        self._remaining -= u

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, WorkBudget):
            return NotImplemented
        return (
            self._limit == other._limit
            and self._remaining == other._remaining
        )

    def __repr__(self) -> str:
        return f"WorkBudget(limit={self._limit}, remaining={self._remaining})"


def resolve_work_budget(budget: WorkBudget | None) -> WorkBudget:
    """Validate an optional ``WorkBudget`` argument, rejecting non-budgets."""
    if budget is None:
        return WorkBudget()
    if not isinstance(budget, WorkBudget):
        raise RoutingError.invalid_parameter(
            "budget",
            f"expected WorkBudget or None, got {type(budget).__name__}",
        )
    return budget
