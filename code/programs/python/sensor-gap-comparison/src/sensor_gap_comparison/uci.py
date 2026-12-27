"""Fixed UCI 374 comparison entry point, implemented in the next slice."""

from __future__ import annotations

from typing import Any


def run_uci374_comparison_v1(
    csv_bytes: bytes,
    *,
    projector: Any,
    candidate_factory: Any,
    scorer: Any,
) -> Any:
    """Run the fixed real, synthetic, and mixed UCI comparison.

    The public signature is reserved before its scheduling and immutable result
    contract are implemented. This deliberate stub gives the regression a
    product-level RED at the API boundary.
    """
    del csv_bytes, projector, candidate_factory, scorer
    raise NotImplementedError("UCI 374 comparison is not implemented yet")
