"""Project caller-held validation records into a pure artifact export state."""

from __future__ import annotations

import math

from sensor_gap_baseline import FeatureScaler

from sensor_gap_comparison import (
    ArtifactBaselineLock,
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    ArtifactExportState,
    CandidateAttempt,
    ScoreSummary,
    UciArmReport,
    UciCandidateAttempt,
    UciScoreRecord,
)
from sensor_gap_comparison.artifact import _mean_validation_mae
from sensor_gap_comparison.uci import _family_eligible, _lock_validation

_ARMS = ("real", "synthetic", "mixed")
_FAMILIES = ("linear", "tanh4")
_SEEDS = (7, 17, 27)
_SIMPLE_FAMILIES = ("carry-forward", "neighbor-change")


def _require_nonnegative(value: object, name: str) -> None:
    """Reject booleans, non-finite numbers, and negative validation metrics."""
    if type(value) is int:
        try:
            converted = float(value)
        except OverflowError as error:
            raise ValueError(f"{name} must be finite") from error
    elif type(value) is float:
        converted = value
    else:
        raise ValueError(f"{name} must be a finite nonnegative number")
    if not math.isfinite(converted) or converted < 0:
        raise ValueError(f"{name} must be finite and nonnegative")


def snapshot_export_state(
    *,
    attempts: tuple[UciCandidateAttempt, ...],
    validation_scores: tuple[UciScoreRecord, ...],
    arm_reports: tuple[UciArmReport, ...],
    development_example: ArtifactDevelopmentExample,
    metadata: ArtifactExportMetadata,
) -> ArtifactExportState:
    """Project one bounded development/validation snapshot."""
    # Role tags are checked as one first pass. No family, arm, summary, tail,
    # or numeric score field is inspected until all tags pass this gate.
    if type(validation_scores) is not tuple or len(validation_scores) > 24:
        raise ValueError("validation score tuple must contain at most 24 entries")
    for record in validation_scores:
        if type(record) is not UciScoreRecord:
            raise TypeError("validation scores must be UciScoreRecord values")
        if type(record.split) is not str or record.split != "validation":
            raise ValueError("snapshot accepts validation scores only")

    if type(attempts) is not tuple or len(attempts) != 18:
        raise ValueError("snapshot requires the exact 18-attempt matrix")
    attempts_by_key: dict[tuple[str, str, int], CandidateAttempt] = {}
    items_by_key: dict[tuple[str, str, int], UciCandidateAttempt] = {}
    for item in attempts:
        if (
            type(item) is not UciCandidateAttempt
            or type(item.arm) is not str
            or item.arm not in _ARMS
            or type(item.attempt) is not CandidateAttempt
        ):
            raise ValueError("snapshot attempts have invalid arm or record types")
        candidate = item.attempt
        if (
            type(candidate.candidate_name) is not str
            or candidate.candidate_name not in _FAMILIES
            or type(candidate.seed) is not int
            or candidate.seed not in _SEEDS
            or type(candidate.status) is not str
            or candidate.status not in ("success", "failed")
        ):
            raise ValueError("snapshot attempt identity or status is invalid")
        key = (item.arm, candidate.candidate_name, candidate.seed)
        if key in attempts_by_key:
            raise ValueError("snapshot attempt keys must be unique")
        attempts_by_key[key] = candidate
        items_by_key[key] = item
    scores_by_key: dict[tuple[str, str, int], UciScoreRecord] = {}
    for record in validation_scores:
        if (
            type(record.family) is not str
            or record.family not in (*_SIMPLE_FAMILIES, *_FAMILIES)
            or type(record.arm) is not str
            or type(record.seed) is not int
            or record.seed not in _SEEDS
            or type(record.summary) is not ScoreSummary
            or type(record.summary.count) is not int
            or record.summary.count != 153
        ):
            raise ValueError("snapshot validation score identity is invalid")
        if record.family in _SIMPLE_FAMILIES:
            if record.arm != "shared":
                raise ValueError("simple validation scores must use the shared arm")
        elif record.arm not in _ARMS:
            raise ValueError("model validation score arm is invalid")
        _require_nonnegative(record.summary.mae, "validation MAE")
        _require_nonnegative(record.summary.p95, "validation p95")
        key = (record.arm, record.family, record.seed)
        if key in scores_by_key:
            raise ValueError("snapshot validation score keys must be unique")
        if record.family in _FAMILIES:
            attempt = attempts_by_key[(record.arm, record.family, record.seed)]
            if attempt.status != "success":
                raise ValueError("failed attempts cannot have validation scores")
        scores_by_key[key] = record

    expected_successful_model_keys = {
        key
        for key, attempt in attempts_by_key.items()
        if key[1] in _FAMILIES and attempt.status == "success"
    }
    observed_model_score_keys = {key for key in scores_by_key if key[1] in _FAMILIES}
    if observed_model_score_keys != expected_successful_model_keys:
        raise ValueError("model validation scores must match successful attempts")

    def pooled_mae(arm: str, family: str) -> float:
        # Normalize the admitted metrics without replacing the original records.
        seed_maes = tuple(
            float(scores_by_key[(arm, family, seed)].summary.mae) for seed in _SEEDS
        )
        return _mean_validation_mae(seed_maes)

    # Simple controls always have all three shared seed summaries. Model
    # families enter the lock only through the runner's same eligibility rule.
    pooled: list[tuple[str, str, float]] = []
    for family in _SIMPLE_FAMILIES:
        if any(("shared", family, seed) not in scores_by_key for seed in _SEEDS):
            raise ValueError("snapshot requires all three shared simple controls")
        pooled.append((family, "shared", pooled_mae("shared", family)))
    for arm in _ARMS:
        for family in _FAMILIES:
            if _family_eligible(arm, family, attempts_by_key):
                pooled.append((family, arm, pooled_mae(arm, family)))
    locked_simple_family, locked_simple_arm, _ = _lock_validation(tuple(pooled))
    baseline_arm = "shared" if locked_simple_arm is None else locked_simple_arm
    baseline_mae = next(
        mae
        for family, arm, mae in pooled
        if family == locked_simple_family and arm == baseline_arm
    )

    if type(arm_reports) is not tuple or len(arm_reports) != len(_ARMS):
        raise ValueError("snapshot requires three canonical arm reports")
    arm_scalers = []
    for expected_arm, report in zip(_ARMS, arm_reports, strict=True):
        if (
            type(report) is not UciArmReport
            or type(report.name) is not str
            or report.name != expected_arm
            or type(report.scaler) is not FeatureScaler
        ):
            raise ValueError("snapshot arm report order or scaler is invalid")
        arm_scalers.append((expected_arm, report.scaler))

    if type(development_example) is not ArtifactDevelopmentExample:
        raise TypeError("snapshot requires an explicit owned development example")
    if type(metadata) is not ArtifactExportMetadata:
        raise TypeError("snapshot requires explicit artifact metadata")

    tanh4_attempts = tuple(
        items_by_key[(arm, "tanh4", seed)] for arm in _ARMS for seed in _SEEDS
    )
    tanh4_scores = tuple(
        scores_by_key[(arm, "tanh4", seed)]
        for arm in _ARMS
        for seed in _SEEDS
        if (arm, "tanh4", seed) in scores_by_key
    )
    return ArtifactExportState(
        tanh4_attempts,
        tanh4_scores,
        tuple(arm_scalers),
        ArtifactBaselineLock(locked_simple_family, baseline_mae),
        development_example,
        metadata,
    )
