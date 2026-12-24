"""Bounded work-budget accounting for ``audio_waveform_peaks`` (``AUD07``).

Both ``WaveformPyramid`` and ``SpectrogramCache`` enforce ``WorkBudget``
upfront (before allocating or mutating state) and per inner loop iteration,
guaranteeing zero uncharged full-buffer scans (**CWE-400 / CWE-407**). Any
exhaustion zeroes ``_remaining = 0`` before raising ``WorkBudgetExhausted``,
and spent work is never rolled back on error.
"""

from __future__ import annotations

from audio_waveform_peaks.error import (
    MAX_WORK_BUDGET,
    PeaksError,
    validate_int_no_bool,
)


class WorkBudget:
    """Explicit bounded non-rollback work counter (``<= MAX_WORK_BUDGET``)."""

    __slots__ = ("_limit", "_remaining")

    def __init__(self, limit: int = MAX_WORK_BUDGET) -> None:
        lim = validate_int_no_bool("limit", limit)
        if lim < 0:
            raise PeaksError.invalid_parameter(
                "limit", "work budget limit must be >= 0"
            )
        if lim > MAX_WORK_BUDGET:
            raise PeaksError.limit_exceeded(
                "MAX_WORK_BUDGET", lim, MAX_WORK_BUDGET
            )
        self._limit = lim
        self._remaining = lim

    @classmethod
    def new(cls, limit: int) -> WorkBudget:
        """Construct a ``WorkBudget`` with ``limit`` in ``0..=MAX_WORK_BUDGET``."""
        return cls(limit)

    @classmethod
    def default_max(cls) -> WorkBudget:
        """Construct a ``WorkBudget`` initialized to ``MAX_WORK_BUDGET``."""
        return cls(MAX_WORK_BUDGET)

    def limit(self) -> int:
        """Return configured budget ceiling."""
        return self._limit

    def remaining(self) -> int:
        """Return remaining uncharged work units."""
        return self._remaining

    def spent(self) -> int:
        """Return work units charged so far."""
        return self._limit - self._remaining

    def check_available(self, needed: int) -> None:
        """Verify upfront that at least ``needed`` units remain.

        Exhaustion zeroes ``_remaining`` before raising ``WorkBudgetExhausted``.
        """
        req = validate_int_no_bool("units", needed)
        if req < 0:
            raise PeaksError.invalid_parameter(
                "units", "work budget units must be >= 0"
            )
        if req > self._remaining:
            prev = self._remaining
            self._remaining = 0
            raise PeaksError.work_budget_exhausted(req, prev)

    def charge(self, units: int) -> None:
        """Charge ``units`` against remaining budget; never rolls back."""
        req = validate_int_no_bool("units", units)
        if req < 0:
            raise PeaksError.invalid_parameter(
                "units", "work budget units must be >= 0"
            )
        if req > self._remaining:
            prev = self._remaining
            self._remaining = 0
            raise PeaksError.work_budget_exhausted(req, prev)
        self._remaining -= req

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, WorkBudget):
            return NotImplemented
        return (
            self._limit == other._limit
            and self._remaining == other._remaining
        )

    def __repr__(self) -> str:
        return (
            f"WorkBudget(limit={self._limit}, remaining={self._remaining})"
        )


def resolve_work_budget(budget: WorkBudget | None) -> WorkBudget:
    """Validate an optional ``WorkBudget`` argument, rejecting wrong types."""
    if budget is None:
        return WorkBudget.default_max()
    if not isinstance(budget, WorkBudget):
        raise PeaksError.invalid_parameter(
            "budget",
            f"expected WorkBudget or None, got {type(budget).__name__}",
        )
    return budget
