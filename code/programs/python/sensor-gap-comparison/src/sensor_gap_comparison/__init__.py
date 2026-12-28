"""Public contract for the bounded native CPU sensor-gap panel."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Literal

from neural_framework import DenseNetwork

from sensor_gap_comparison.artifact import (
    MAX_ARTIFACT_BYTES,
    ArtifactBaselineLock,
    ArtifactDatasetProvenance,
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    ArtifactExportResult,
    ArtifactExportState,
    ArtifactReplayResult,
    ValidatedArtifactEnvelope,
    ValidatedCheckpoint,
    encode_artifact,
    export_artifact,
    read_artifact,
    read_validated_artifact,
    replay_artifact,
    validate_checkpoint_triplet,
)
from sensor_gap_comparison.uci import (
    DevelopmentGapWork,
    prepare_uci374_development_gap_v1,
    run_uci374_comparison_v1,
    run_uci374_development_artifact_v1,
)


@dataclass(frozen=True, slots=True)
class SeriesPlan:
    """One explicit task generator configuration in the fixed panel."""

    config: object


@dataclass(frozen=True, slots=True)
class GapPlan:
    """One fixed gap start, length, and observable anchor step."""

    start_step: int
    gap_steps: int
    anchor_step: int


@dataclass(frozen=True, slots=True)
class CandidatePlan:
    """One explicitly named native model shape and seed family."""

    backend: str
    name: str
    widths: tuple[int, ...]
    activations: tuple[str, ...]
    parameter_count: int
    seeds: tuple[int, ...]


@dataclass(frozen=True, slots=True)
class PanelManifest:
    """Versioned inputs and explicit budgets for one reproducible panel."""

    version: int
    source_identity: str
    generator_version: int
    preprocessing_identity: str
    series: tuple[SeriesPlan, ...]
    gaps: tuple[GapPlan, ...]
    candidates: tuple[CandidatePlan, ...]
    learning_rate: float
    updates: int
    batch_size: int
    max_matrix_macs: int


@dataclass(frozen=True, slots=True)
class ScoreInput:
    """A semantically identified score request with its ordered paired keys."""

    split: Literal["validation", "test"]
    family: str
    seeds: tuple[int, ...]
    paired_keys: tuple[tuple[str, int, int], ...]
    absolute_errors: tuple[float, ...]


@dataclass(frozen=True, slots=True)
class ScoreSummary:
    """A finite MAE and nearest-rank p95 result."""

    count: int
    mae: float
    p95: float


@dataclass(frozen=True, slots=True)
class UciArmReport:
    """One arm's ordered sources and train-fitted scaler provenance."""

    name: str
    source_ids: tuple[str, ...]
    scaler: object
    training_rows: int
    scaler_numeric_payload_bytes: int
    training_records_sha256: str


@dataclass(frozen=True, slots=True)
class UciScoreRecord:
    """One seed's score and descriptive horizon/block tails."""

    split: Literal["validation", "test"]
    family: str
    arm: str
    seed: int
    summary: ScoreSummary
    horizon_p95: tuple[tuple[int, float], ...]
    block_mae: tuple[tuple[int, float], ...]
    block_mae_range: tuple[float, float]


@dataclass(frozen=True, slots=True)
class UciPairedContrast:
    """Candidate-minus-simple absolute-error differences on common keys."""

    split: Literal["validation", "test"]
    family: str
    arm: str
    seed: int
    mean_difference: float
    horizon_differences: tuple[tuple[int, float], ...]
    block_differences: tuple[tuple[int, float], ...]
    block_difference_range: tuple[float, float]


@dataclass(frozen=True, slots=True)
class UciExampleTrace:
    """One fixed test-step reconstruction beside its locked simple rule."""

    key: tuple[str, int, int]
    anchor_step: int
    anchor_t4_c: float
    observed_features: tuple[float, float, float, float, float, float, float, float]
    family: str
    arm: str
    seed: int
    predicted_correction_c: float
    reconstructed_t4_c: float
    measured_t4_c: float
    absolute_error_c: float
    simple_family: str
    simple_prediction_c: float
    simple_absolute_error_c: float
    paired_absolute_error_difference_c: float


@dataclass(frozen=True, slots=True)
class UciCandidateAttempt:
    """One native seed attempt with its comparison arm identity."""

    arm: str
    attempt: CandidateAttempt


@dataclass(frozen=True, slots=True)
class UciComparisonReport:
    """Immutable real/synthetic/mixed UCI comparison with frozen locks."""

    source_identity: str
    preprocessing_identity: str
    schedule: tuple[tuple[str, int, int, int, int, int, int], ...]
    dataset_id: int
    member_name: str
    member_bytes: int
    member_sha256: str
    citation: str
    article_doi: str
    license_uri: str
    timezone: str
    transformation_notes: tuple[str, ...]
    arms: tuple[UciArmReport, ...]
    attempts: tuple[UciCandidateAttempt, ...]
    validation_scores: tuple[UciScoreRecord, ...]
    pooled_validation_mae: tuple[tuple[str, str, float], ...]
    locked_simple_family: str
    locked_simple_arm: str | None
    locked_tanh4_arm: str | None
    test_roster: tuple[tuple[str, str | None], ...]
    test_scores: tuple[UciScoreRecord, ...]
    paired_contrasts: tuple[UciPairedContrast, ...]
    example: UciExampleTrace | None
    training_rows_per_arm: int
    validation_rows_per_arm: int
    test_rows: int
    coverage: tuple[tuple[str, int], ...]
    fallback_counts: tuple[tuple[str, int], ...]
    total_training_macs: int
    checkpoint_encoded_bytes: int
    not_measured: tuple[str, ...]


@dataclass(frozen=True, slots=True)
class CheckpointSlot:
    """One data-only checkpoint and its canonical encoded size."""

    step: int
    document_json: bytes
    sha256: str
    parity: str
    canonical_json_bytes: int


@dataclass(frozen=True, slots=True)
class CandidateAttempt:
    """One candidate seed outcome, including bounded cost and checkpoints."""

    candidate_name: str
    seed: int
    status: str
    completed_updates: int
    attempted_updates: int
    matrix_macs_lower: int
    matrix_macs_upper: int
    parameter_payload_bytes: int
    checkpoints: tuple[CheckpointSlot, ...]
    failed_checkpoint_step: int | None
    unreached_checkpoint_steps: tuple[int, ...]


@dataclass(frozen=True, slots=True)
class PanelReport:
    """Immutable report of all attempts, validation locks, and selected tests."""

    attempts: tuple[CandidateAttempt, ...]
    manifest_version: int
    source_identity: str
    generator_version: int
    preprocessing_identity: str
    simple_validation_scores: tuple[tuple[str, ScoreSummary], ...]
    linear_validation_scores: tuple[ScoreSummary, ...]
    network_validation_scores: tuple[tuple[str, ScoreSummary], ...]
    locked_simple_family: str
    locked_network_family: str | None
    test_scores: tuple[tuple[str, ScoreSummary], ...]
    scaler: object
    source_ids: tuple[str, ...]
    scaler_numeric_payload_bytes: int
    not_measured: tuple[str, ...]


def create_native_candidate(candidate_plan: CandidatePlan, seed: int) -> DenseNetwork:
    """Create one supported candidate using neural-framework DenseNetwork."""
    from sensor_gap_comparison.core import create_native_candidate as create

    return create(candidate_plan, seed)


def score_errors(score_input: ScoreInput) -> ScoreSummary:
    """Score finite absolute errors using MAE and nearest-rank p95."""
    from sensor_gap_comparison.core import score_errors as score

    return score(score_input)


def train_candidate(
    candidate_plan: CandidatePlan,
    seed: int,
    scaled_rows: tuple[tuple[float, ...], ...],
    residual_targets: tuple[float, ...],
    *,
    candidate_factory: object,
) -> CandidateAttempt:
    """Run one fixed candidate seed schedule without retaining a trace."""
    from sensor_gap_comparison.core import train_candidate as train

    return train(
        candidate_plan,
        seed,
        scaled_rows,
        residual_targets,
        candidate_factory=candidate_factory,
    )


def run_panel(
    manifest: PanelManifest,
    *,
    task_loader: object,
    projector: object,
    candidate_factory: object,
    scorer: object,
) -> PanelReport:
    """Validate and run one bounded panel through explicit collaborators."""
    from sensor_gap_comparison.core import run_panel as run

    return run(
        manifest,
        task_loader=task_loader,
        projector=projector,
        candidate_factory=candidate_factory,
        scorer=scorer,
    )


__all__ = [
    "ArtifactBaselineLock",
    "ArtifactDatasetProvenance",
    "ArtifactDevelopmentExample",
    "ArtifactExportMetadata",
    "ArtifactExportResult",
    "ArtifactExportState",
    "ArtifactReplayResult",
    "MAX_ARTIFACT_BYTES",
    "CandidateAttempt",
    "CandidatePlan",
    "CheckpointSlot",
    "DevelopmentGapWork",
    "GapPlan",
    "PanelManifest",
    "PanelReport",
    "ScoreInput",
    "ScoreSummary",
    "SeriesPlan",
    "ValidatedArtifactEnvelope",
    "ValidatedCheckpoint",
    "UciArmReport",
    "UciCandidateAttempt",
    "UciComparisonReport",
    "UciExampleTrace",
    "UciPairedContrast",
    "UciScoreRecord",
    "create_native_candidate",
    "encode_artifact",
    "export_artifact",
    "prepare_uci374_development_gap_v1",
    "read_artifact",
    "read_validated_artifact",
    "replay_artifact",
    "run_panel",
    "run_uci374_comparison_v1",
    "run_uci374_development_artifact_v1",
    "score_errors",
    "train_candidate",
    "validate_checkpoint_triplet",
]
