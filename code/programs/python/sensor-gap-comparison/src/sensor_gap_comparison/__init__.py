"""Public contract for the bounded native CPU sensor-gap panel."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Literal

from neural_framework import DenseNetwork

from sensor_gap_comparison.uci import run_uci374_comparison_v1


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
    "CandidateAttempt",
    "CandidatePlan",
    "CheckpointSlot",
    "GapPlan",
    "PanelManifest",
    "PanelReport",
    "ScoreInput",
    "ScoreSummary",
    "SeriesPlan",
    "create_native_candidate",
    "run_panel",
    "run_uci374_comparison_v1",
    "score_errors",
    "train_candidate",
]

