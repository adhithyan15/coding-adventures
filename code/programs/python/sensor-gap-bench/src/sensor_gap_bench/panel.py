"""Bind existing comparison operations and select report-safe metadata."""

from __future__ import annotations

from dataclasses import asdict

from sensor_gap_baseline import fit_scaler, project_gap, transform
from sensor_gap_comparison import (
    CandidateAttempt,
    CandidatePlan,
    GapPlan,
    PanelManifest,
    PanelReport,
    SeriesPlan,
    UciComparisonReport,
    create_native_candidate,
    run_panel,
    run_uci374_comparison_v1,
    score_errors,
)
from sensor_gap_task import (
    DropoutEvent,
    Fixture,
    GeneratorConfig,
    generate_fixture,
    task_manifest,
)

_BACKEND = "neural-framework/DenseNetwork/matrix/native"


class _Projector:
    project_gap = staticmethod(project_gap)
    fit_scaler = staticmethod(fit_scaler)
    transform = staticmethod(transform)


class _Factory:
    create = staticmethod(create_native_candidate)


class _Scorer:
    score = staticmethod(score_errors)


def synthetic_manifest() -> PanelManifest:
    """Supply the fixed CPU panel from the comparison, unchanged at the CLI."""
    series = tuple(
        SeriesPlan(
            GeneratorConfig(
                series_id=f"p{index:02d}",
                seed=101 + index,
                rows_per_series=192,
                temperature_offsets_millicelsius=(100 * index,) * 9,
                humidity_offsets_millipercent=(-200 * index,) * 9,
                pulses=(),
                noise_millicelsius=0 if index == 0 else 30,
                dropout_events=(DropoutEvent("T4", 82, 2), DropoutEvent("RH_4", 82, 2)),
                t4_outage_threshold_millicelsius=None,
            )
        )
        for index in range(5)
    )
    return PanelManifest(
        version=1,
        source_identity="sensor-gap-task/synthetic-v1/panel-v1",
        generator_version=task_manifest().version,
        preprocessing_identity="sensor-gap-baseline/features-v1/population-v1",
        series=series,
        gaps=(GapPlan(36, 3, 35), GapPlan(84, 12, 81), GapPlan(144, 36, 143)),
        candidates=(
            CandidatePlan("native", "linear", (8, 1), ("linear",), 9, (7, 17, 27)),
            CandidatePlan(
                "native", "tanh4", (8, 4, 1), ("tanh", "linear"), 41, (7, 17, 27)
            ),
            CandidatePlan(
                "native", "tanh8", (8, 8, 1), ("tanh", "linear"), 81, (7, 17, 27)
            ),
        ),
        learning_rate=0.01,
        updates=256,
        batch_size=32,
        max_matrix_macs=2_490_368,
    )


def _load_synthetic(manifest: PanelManifest) -> tuple[Fixture, ...]:
    return tuple(generate_fixture(series.config) for series in manifest.series)


def _attempt(attempt: CandidateAttempt) -> dict:
    # Only checkpoint identities, counts and restore parity cross the boundary.
    return {
        "candidate": attempt.candidate_name,
        "seed": attempt.seed,
        "status": attempt.status,
        "completed_updates": attempt.completed_updates,
        "attempted_updates": attempt.attempted_updates,
        "matrix_macs_lower": attempt.matrix_macs_lower,
        "matrix_macs_upper": attempt.matrix_macs_upper,
        "parameter_payload_bytes": attempt.parameter_payload_bytes,
        "failed_checkpoint_step": attempt.failed_checkpoint_step,
        "unreached_checkpoint_steps": attempt.unreached_checkpoint_steps,
        "checkpoints": [
            {
                "step": slot.step,
                "sha256": slot.sha256,
                "parity": slot.parity,
                "canonical_json_bytes": slot.canonical_json_bytes,
            }
            for slot in attempt.checkpoints
        ],
    }


def synthetic_document(report: PanelReport) -> dict:
    """Project the CPU result with losses and a possibly absent network lock."""
    tests = dict(report.test_scores)
    simple = tests[report.locked_simple_family]
    # Scores share the fixed test roster. A difference of the ensemble MAEs
    # equals the paired mean absolute-error difference on those same keys.
    paired = [
        {"family": name, "mean_difference": score.mae - simple.mae}
        for name, score in report.test_scores
        if name != report.locked_simple_family
    ]
    return {
        "schema_version": 1,
        "command": "synthetic",
        "backend": _BACKEND,
        "manifest_version": report.manifest_version,
        "generator_version": report.generator_version,
        "source_identity": report.source_identity,
        "preprocessing_identity": report.preprocessing_identity,
        "source_ids": report.source_ids,
        "locks": {
            "simple_family": report.locked_simple_family,
            "network_family": report.locked_network_family,
        },
        "validation": {
            "simple": {
                name: asdict(score) for name, score in report.simple_validation_scores
            },
            "linear": [asdict(score) for score in report.linear_validation_scores],
            "network": {
                name: asdict(score) for name, score in report.network_validation_scores
            },
        },
        "test_scores": {name: asdict(score) for name, score in report.test_scores},
        "simple_comparison": {
            "family": report.locked_simple_family,
            "test_score": asdict(simple),
        },
        "paired_test_mae_differences": paired,
        "attempts": [_attempt(attempt) for attempt in report.attempts],
        "coverage": {"target_steps": {"train": 153, "validation": 51, "test": 51}},
        "scaler_numeric_payload_bytes": report.scaler_numeric_payload_bytes,
        "not_measured": report.not_measured,
        "host_costs": "unmeasured",
        "evidence_scope": "fixed-synthetic-panel",
    }


def uci_document(report: UciComparisonReport) -> dict:
    """Select metrics and identities from the fixed one-house comparison."""
    return {
        "schema_version": 1,
        "command": "uci374",
        "backend": _BACKEND,
        "source_identity": report.source_identity,
        "preprocessing_identity": report.preprocessing_identity,
        "provenance": {
            "dataset_id": report.dataset_id,
            "member_name": report.member_name,
            "member_bytes": report.member_bytes,
            "member_sha256": report.member_sha256,
            "citation": report.citation,
            "article_doi": report.article_doi,
            "license_uri": report.license_uri,
            "timezone": report.timezone,
            "transformation_notes": report.transformation_notes,
        },
        "schedule": report.schedule,
        "locks": {
            "simple_family": report.locked_simple_family,
            "simple_arm": report.locked_simple_arm,
            "tanh4_arm": report.locked_tanh4_arm,
            "test_roster": report.test_roster,
        },
        "coverage": dict(report.coverage),
        "fallback_counts": dict(report.fallback_counts),
        "target_steps_per_role": {
            "train": report.training_rows_per_arm,
            "validation": report.validation_rows_per_arm,
            "test": report.test_rows,
        },
        "arms": [
            {
                "name": arm.name,
                "source_ids": arm.source_ids,
                "training_rows": arm.training_rows,
                "scaler_numeric_payload_bytes": arm.scaler_numeric_payload_bytes,
                "training_records_sha256": arm.training_records_sha256,
            }
            for arm in report.arms
        ],
        "attempts": [
            {"arm": item.arm, **_attempt(item.attempt)} for item in report.attempts
        ],
        "validation_scores": [asdict(score) for score in report.validation_scores],
        "pooled_validation_mae": report.pooled_validation_mae,
        "test_scores": [asdict(score) for score in report.test_scores],
        "simple_comparison": {
            "family": report.locked_simple_family,
            "arm": report.locked_simple_arm,
            "test_scores": [
                asdict(score)
                for score in report.test_scores
                if score.family == report.locked_simple_family
                and score.arm == (report.locked_simple_arm or "shared")
            ],
        },
        "paired_contrasts": [asdict(contrast) for contrast in report.paired_contrasts],
        "total_training_macs": report.total_training_macs,
        "checkpoint_encoded_bytes": report.checkpoint_encoded_bytes,
        "not_measured": report.not_measured,
        "host_costs": "unmeasured",
        "evidence_scope": "single-house-artificial-mask-exploratory",
    }


def run_synthetic(*, candidate_factory: object | None = None) -> dict:
    """Use the repository operations once, with no implicit host services."""
    return synthetic_document(
        run_panel(
            synthetic_manifest(),
            task_loader=_load_synthetic,
            projector=_Projector(),
            candidate_factory=_Factory()
            if candidate_factory is None
            else candidate_factory,
            scorer=_Scorer(),
        )
    )


def run_uci(member: bytes, *, candidate_factory: object | None = None) -> dict:
    """Leave canonical member verification to the existing pure UCI loader."""
    return uci_document(
        run_uci374_comparison_v1(
            member,
            projector=_Projector(),
            candidate_factory=_Factory()
            if candidate_factory is None
            else candidate_factory,
            scorer=_Scorer(),
        )
    )
