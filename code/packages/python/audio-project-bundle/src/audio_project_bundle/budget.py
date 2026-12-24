"""Explicit non-rollback CPU work and cumulative allocation budgeting (``AUD10``).

Every parser, serializer, validator, checksum, and recovery routine accepts
``budget: WorkBudget | None``.

Discipline:
- **Upfront checks**: Large scans or allocations call :meth:`WorkBudget.check_available`
  before committing work or allocating buffers.
- **No rollback on error**: Once :meth:`WorkBudget.charge` or
  :meth:`WorkBudget.charge_alloc` advances counters—or exhausts a limit, which
  immediately zeros ``_remaining``—subsequent failures never restore spent
  budget, preventing amplification via repeated failing calls.
"""

from __future__ import annotations

from audio_project_bundle.error import (
    MAX_ALLOC_BYTES,
    MAX_WORK_BUDGET,
    BundleError,
    validate_int_no_bool,
)


class WorkBudget:
    """Cumulative CPU work and heap allocation budget (**CWE-400 / CWE-789**)."""

    __slots__ = (
        "_max_work",
        "_spent_work",
        "_remaining",
        "_max_alloc_bytes",
        "_alloc_used",
        "_remaining_alloc",
    )

    def __init__(
        self,
        max_work: int = MAX_WORK_BUDGET,
        max_alloc_bytes: int = MAX_ALLOC_BYTES,
    ) -> None:
        mw = validate_int_no_bool("max_work", max_work)
        if mw < 0:
            raise BundleError.invalid_input("max_work", "must be >= 0")
        if mw > MAX_WORK_BUDGET:
            raise BundleError.limit_exceeded(
                "MAX_WORK_BUDGET", mw, MAX_WORK_BUDGET
            )
        ma = validate_int_no_bool("max_alloc_bytes", max_alloc_bytes)
        if ma < 0:
            raise BundleError.invalid_input("max_alloc_bytes", "must be >= 0")
        if ma > MAX_ALLOC_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_ALLOC_BYTES", ma, MAX_ALLOC_BYTES
            )
        self._max_work = mw
        self._spent_work = 0
        self._remaining = mw
        self._max_alloc_bytes = ma
        self._alloc_used = 0
        self._remaining_alloc = ma

    @classmethod
    def new(cls) -> WorkBudget:
        """Construct a fresh budget with ``MAX_WORK_BUDGET`` and ``MAX_ALLOC_BYTES``."""
        return cls(MAX_WORK_BUDGET, MAX_ALLOC_BYTES)

    @classmethod
    def with_limits(
        cls,
        max_work: int = MAX_WORK_BUDGET,
        max_alloc_bytes: int = MAX_ALLOC_BYTES,
    ) -> WorkBudget:
        """Construct a budget with caller-specified bounds capped at global limits."""
        return cls(max_work, max_alloc_bytes)

    def max_work(self) -> int:
        """Return configured maximum work units."""
        return self._max_work

    def limit(self) -> int:
        """Return configured maximum work units."""
        return self._max_work

    def spent_work(self) -> int:
        """Return work units spent so far (monotonic; never rolled back)."""
        return self._spent_work

    def remaining_work(self) -> int:
        """Return remaining work units before exhaustion."""
        return self._remaining

    def remaining(self) -> int:
        """Return remaining work units before exhaustion."""
        return self._remaining

    def max_alloc_bytes(self) -> int:
        """Return configured maximum cumulative allocation bytes."""
        return self._max_alloc_bytes

    def alloc_used(self) -> int:
        """Return cumulative allocation bytes charged so far (monotonic)."""
        return self._alloc_used

    def remaining_alloc(self) -> int:
        """Return remaining allocation bytes before limit failure."""
        return self._remaining_alloc

    def check_available(self, work: int, alloc_bytes: int = 0) -> None:
        """Verify upfront that ``work`` units and ``alloc_bytes`` are available."""
        w = validate_int_no_bool("units", work)
        if w < 0:
            raise BundleError.invalid_input(
                "units", "work budget units must be >= 0"
            )
        ab = validate_int_no_bool("alloc_bytes", alloc_bytes)
        if ab < 0:
            raise BundleError.invalid_input(
                "alloc_bytes", "allocation bytes must be >= 0"
            )
        if w > self._remaining:
            rem = self._remaining
            self._remaining = 0
            self._spent_work = self._max_work
            raise BundleError.work_budget_exhausted(w, rem)
        if ab > self._remaining_alloc:
            used = self._alloc_used
            self._remaining_alloc = 0
            self._alloc_used = self._max_alloc_bytes
            raise BundleError.limit_exceeded(
                "MAX_ALLOC_BYTES", used + ab, self._max_alloc_bytes
            )

    def charge(self, units: int) -> None:
        """Charge ``units`` work against this budget; never rolls back."""
        u = validate_int_no_bool("units", units)
        if u < 0:
            raise BundleError.invalid_input(
                "units", "work budget units must be >= 0"
            )
        if u > self._remaining:
            rem = self._remaining
            self._remaining = 0
            self._spent_work = self._max_work
            raise BundleError.work_budget_exhausted(u, rem)
        self._spent_work += u
        self._remaining -= u

    def charge_alloc(self, byte_count: int) -> None:
        """Charge ``byte_count`` cumulative allocation bytes; never rolls back."""
        b = validate_int_no_bool("byte_count", byte_count)
        if b < 0:
            raise BundleError.invalid_input(
                "byte_count", "allocation bytes must be >= 0"
            )
        if b > self._remaining_alloc:
            used = self._alloc_used
            self._remaining_alloc = 0
            self._alloc_used = self._max_alloc_bytes
            raise BundleError.limit_exceeded(
                "MAX_ALLOC_BYTES", used + b, self._max_alloc_bytes
            )
        self._alloc_used += b
        self._remaining_alloc -= b

    def charge_both(self, work: int, alloc_bytes: int) -> None:
        """Atomically verify and charge both ``work`` units and ``alloc_bytes``."""
        self.check_available(work, alloc_bytes)
        self._spent_work += work
        self._remaining -= work
        self._alloc_used += alloc_bytes
        self._remaining_alloc -= alloc_bytes


def resolve_work_budget(budget: WorkBudget | None) -> WorkBudget:
    """Validate an optional ``WorkBudget`` argument, rejecting wrong types."""
    if budget is None:
        return WorkBudget()
    if not isinstance(budget, WorkBudget):
        raise BundleError.invalid_input(
            "budget",
            f"expected WorkBudget or None, got {type(budget).__name__}",
        )
    return budget
