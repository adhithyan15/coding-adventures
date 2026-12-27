"""Fixed UCI 374 comparison entry point and private scheduling contract."""

from __future__ import annotations


def _uci_schedule_v1() -> tuple[tuple[str, int, int, int, int, int, int], ...]:
    """Return (role, lower, upper, block, start, length, anchor) fixed rows."""
    raise NotImplementedError("UCI v1 schedule is not implemented yet")


def run_uci374_comparison_v1(
    csv_bytes: bytes,
    *,
    projector: object,
    candidate_factory: object,
    scorer: object,
) -> object:
    """Run the fixed real, synthetic, and mixed UCI comparison."""
    del csv_bytes, projector, candidate_factory, scorer
    raise NotImplementedError("UCI 374 comparison is not implemented yet")
