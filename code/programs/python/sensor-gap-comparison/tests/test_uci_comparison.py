"""Regression entry point against the caller-supplied audited UCI member."""

from __future__ import annotations

from pathlib import Path

from sensor_gap_comparison import run_uci374_comparison_v1


_MEMBER = Path(
    "/workspace/coding-adventures/.codex/warehouse/receipts/"
    "ASTRA-23777-uci374-original-audit-2732b3c9-v1/energydata_complete.csv"
)


def test_valid_audited_member_reaches_an_immutable_comparison_result() -> None:
    """Use the independent caller harness; the package itself receives bytes."""
    csv_bytes = _MEMBER.read_bytes()

    result = run_uci374_comparison_v1(
        csv_bytes,
        projector=object(),
        candidate_factory=object(),
        scorer=object(),
    )

    assert result.source_identity == "uci-374/indoor-v1/real-synthetic-mixed-v1"
    assert result.training_rows_per_arm == 153
    assert result.validation_rows_per_arm == 153
    assert result.test_rows == 153
    assert result.__dataclass_params__.frozen is True
