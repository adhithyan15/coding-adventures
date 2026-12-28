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
    if not _valid_build_digest(expected_source_sha256) or not _valid_build_digest(
        expected_wheel_sha256
    ):
        raise ValueError("expected build identities must be lowercase SHA-256")
    if not callable(permission):
        raise TypeError("build permission must be callable")

    def authorize(
        metadata: ArtifactExportMetadata,
        development_example: ArtifactDevelopmentExample,
    ) -> bool:
        if (
            type(metadata) is not ArtifactExportMetadata
            or not _valid_build_digest(metadata.source_sha256)
            or not _valid_build_digest(metadata.wheel_sha256)
            or metadata.source_sha256 != expected_source_sha256
            or metadata.wheel_sha256 != expected_wheel_sha256
        ):
            return False
        return permission(metadata, development_example) is True

    return authorize


def _valid_build_digest(value: object) -> bool:
    """Accept only the exact lowercase wire spelling of a SHA-256 digest."""
    return (
        type(value) is str
        and len(value) == 64
        and all(character in "0123456789abcdef" for character in value)
    )
