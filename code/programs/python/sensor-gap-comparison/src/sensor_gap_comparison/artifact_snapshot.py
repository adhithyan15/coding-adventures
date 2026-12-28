"""Project caller-held validation records into a pure artifact export state."""

from __future__ import annotations

from sensor_gap_comparison import (
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    ArtifactExportState,
    UciArmReport,
    UciCandidateAttempt,
    UciScoreRecord,
)


def snapshot_export_state(
    *,
    attempts: tuple[UciCandidateAttempt, ...],
    validation_scores: tuple[UciScoreRecord, ...],
    arm_reports: tuple[UciArmReport, ...],
    development_example: ArtifactDevelopmentExample,
    metadata: ArtifactExportMetadata,
) -> ArtifactExportState:
    """Project one bounded development/validation snapshot."""
    raise NotImplementedError
