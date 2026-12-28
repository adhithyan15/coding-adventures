"""Injectable application edge for an already assembled artifact export."""

from __future__ import annotations

from collections.abc import Callable

from sensor_gap_comparison import (
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    ArtifactExportResult,
    ArtifactExportState,
)


def export_to_sink(
    state: ArtifactExportState,
    *,
    authorize: Callable[[ArtifactExportMetadata, ArtifactDevelopmentExample], bool],
    sink: Callable[[bytes, str], object],
) -> ArtifactExportResult:
    """Bind export to explicit application-owned authorization and storage."""
    raise NotImplementedError
