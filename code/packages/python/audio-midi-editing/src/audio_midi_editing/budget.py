"""Bounded work and cumulative allocation accounting for ``audio_midi_editing``
(``AUD09``).

Every scanning, quantizing, humanizing, chord/arp generation, scale-snapping,
RDP thinning, interpolation, and transcription routine receives a
``WorkBudget``:

1. Callers check upfront capacity via ``check_available`` and ``check_alloc``
   before scanning or allocating (**CWE-400**).
2. Allocations and inner-loop iterations charge directly on ``WorkBudget``.
3. Spent work and allocation bytes are **never** rolled back on error, and any
   work-budget exhaustion zeroes ``_remaining = 0`` (**CWE-400 / CWE-407**).
"""

from __future__ import annotations

from audio_midi_editing.error import (
    MAX_ALLOC_BYTES,
    MAX_WORK_BUDGET,
    MidiEditError,
    checked_alloc_bytes,
    validate_int_no_bool,
)
from audio_midi_editing.warrant_ops import charge_work_and_alloc_nat


class WorkBudget:
    """Explicit non-rollback work and cumulative allocation counter."""

    __slots__ = ("_work_limit", "_remaining", "_alloc_limit", "_alloc_used")

    def __init__(
        self,
        work_limit: int = MAX_WORK_BUDGET,
        alloc_limit: int = MAX_ALLOC_BYTES,
    ) -> None:
        wl = validate_int_no_bool("work_limit", work_limit)
        if wl < 0:
            raise MidiEditError.invalid_parameter(
                "work_limit", "work_limit must be >= 0"
            )
        if wl > MAX_WORK_BUDGET:
            raise MidiEditError.limit_exceeded(
                "MAX_WORK_BUDGET", wl, MAX_WORK_BUDGET
            )
        al = validate_int_no_bool("alloc_limit", alloc_limit)
        if al < 0:
            raise MidiEditError.invalid_parameter(
                "alloc_limit", "alloc_limit must be >= 0"
            )
        if al > MAX_ALLOC_BYTES:
            raise MidiEditError.limit_exceeded(
                "MAX_ALLOC_BYTES", al, MAX_ALLOC_BYTES
            )
        self._work_limit = wl
        self._remaining = wl
        self._alloc_limit = al
        self._alloc_used = 0

    @classmethod
    def with_limits(cls, work_limit: int, alloc_limit: int) -> WorkBudget:
        """Construct a ``WorkBudget`` with explicit work and allocation caps."""
        return cls(work_limit=work_limit, alloc_limit=alloc_limit)

    @classmethod
    def default_max(cls) -> WorkBudget:
        """Construct a ``WorkBudget`` at ``(MAX_WORK_BUDGET, MAX_ALLOC_BYTES)``."""
        return cls(work_limit=MAX_WORK_BUDGET, alloc_limit=MAX_ALLOC_BYTES)

    def limit(self) -> int:
        """Return configured work ceiling."""
        return self._work_limit

    def remaining(self) -> int:
        """Return remaining uncharged work units."""
        return self._remaining

    def spent(self) -> int:
        """Return work units permanently charged so far."""
        return self._work_limit - self._remaining

    def alloc_limit(self) -> int:
        """Return configured cumulative allocation ceiling in bytes."""
        return self._alloc_limit

    def alloc_used(self) -> int:
        """Return cumulative allocation bytes permanently charged so far."""
        return self._alloc_used

    def alloc_remaining(self) -> int:
        """Return remaining cumulative allocation bytes available."""
        return self._alloc_limit - self._alloc_used

    def check_available(self, needed_work: int) -> None:
        """Verify upfront that at least ``needed_work`` units remain."""
        u = validate_int_no_bool("needed_work", needed_work)
        if u < 0:
            raise MidiEditError.invalid_parameter(
                "needed_work", "needed_work must be >= 0"
            )
        if u > self._remaining:
            rem = self._remaining
            self._remaining = 0
            raise MidiEditError.work_budget_exhausted(u, rem)

    def check_alloc(self, needed_bytes: int) -> None:
        """Verify upfront that ``needed_bytes`` fit within remaining alloc cap."""
        b = validate_int_no_bool("needed_bytes", needed_bytes)
        if b < 0:
            raise MidiEditError.invalid_parameter(
                "needed_bytes", "needed_bytes must be >= 0"
            )
        total = self._alloc_used + b
        if total > self._alloc_limit:
            raise MidiEditError.limit_exceeded(
                "MAX_ALLOC_BYTES", total, self._alloc_limit
            )

    def check_alloc_items(self, count: int, elem_bytes: int) -> int:
        """Verify upfront that ``count * elem_bytes`` fit within alloc cap."""
        total_bytes = checked_alloc_bytes(count, elem_bytes)
        self.check_alloc(total_bytes)
        return total_bytes

    def charge(self, units: int) -> None:
        """Permanently charge ``units`` of work; zeroes ``_remaining`` on exhaustion."""
        u = validate_int_no_bool("units", units)
        if u < 0:
            raise MidiEditError.invalid_parameter(
                "units", "work budget units must be >= 0"
            )
        if u > self._remaining:
            rem = self._remaining
            self._remaining = 0
            raise MidiEditError.work_budget_exhausted(u, rem)
        next_rem, _ = charge_work_and_alloc_nat(
            self._remaining, u, self._alloc_used, 0
        )
        self._remaining = next_rem

    def charge_alloc(self, n_bytes: int) -> None:
        """Permanently charge ``n_bytes`` of cumulative allocation against ``self``."""
        self.check_alloc(n_bytes)
        _, next_alloc = charge_work_and_alloc_nat(
            self._remaining, 0, self._alloc_used, n_bytes
        )
        self._alloc_used = next_alloc

    def reserve_output(
        self, count: int, elem_bytes: int, work_units: int
    ) -> None:
        """Check and charge ``count * elem_bytes`` allocation and ``work_units``."""
        total_bytes = self.check_alloc_items(count, elem_bytes)
        self.check_available(work_units)
        self.charge(work_units)
        self.charge_alloc(total_bytes)


def resolve_work_budget(budget: WorkBudget | None) -> WorkBudget:
    """Validate an optional ``WorkBudget`` argument, rejecting invalid types."""
    if budget is None:
        return WorkBudget.default_max()
    if not isinstance(budget, WorkBudget):
        raise MidiEditError.invalid_parameter(
            "budget",
            f"expected WorkBudget or None, got {type(budget).__name__}",
        )
    return budget
