"""Injectable application edge for an already assembled artifact export."""

from __future__ import annotations

from collections.abc import Callable

from sensor_gap_comparison import (
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    ArtifactExportResult,
    ArtifactExportState,
    export_artifact,
)


def export_to_sink(
    state: ArtifactExportState,
    *,
    authorize: Callable[[ArtifactExportMetadata, ArtifactDevelopmentExample], bool],
    sink: Callable[[bytes, str], object],
) -> ArtifactExportResult:
    """Bind export to explicit application-owned authorization and storage."""
    if not callable(authorize) or not callable(sink):
        raise TypeError("export requires an authorizer and a sink")

    result = export_artifact(state)
    if result.status == "benchmark-only":
        return result

    artifact = result.artifact
    if artifact is None:
        raise RuntimeError("exported result from the pure exporter has no artifact")

    if authorize(state.metadata, state.development_example) is not True:
        raise PermissionError("artifact export was not authorized")

    sink(artifact.document_json, artifact.sha256)
    return result


def bind_build_authorizer(
    *,
    expected_source_sha256: str,
    expected_wheel_sha256: str,
    permission: Callable[[ArtifactExportMetadata, ArtifactDevelopmentExample], bool],
) -> Callable[[ArtifactExportMetadata, ArtifactDevelopmentExample], bool]:
    """Bind caller-supplied build pins to one explicit permission policy."""
    raise NotImplementedError
