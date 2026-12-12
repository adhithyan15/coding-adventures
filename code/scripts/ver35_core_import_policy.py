"""Refuse known violations in a fixed core/alloc import snapshot (VER35az).

Loaded identities, not alias spelling, decide this finite policy. Satisfying it
does not prove dependency/body/effect closure or authenticate invented packets.
All input bytes pass the independent bounded schema receiver first. No host
service, configurable allowlist, backend or publication authority exists here.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass

from ver35_extern_projection import ExternError, decode_extern_projection

BASELINE = frozenset(("core", "alloc", "compiler_builtins"))


class ImportPolicyError(Exception):
    """Fixed refusal without input names, aliases, declarations or paths."""


@dataclass(frozen=True)
class ImportSnapshotCheck:
    projection_length: int
    projection_sha256: str
    declaration_count: int
    loaded_crate_count: int
    local_self_count: int
    unprojected_use_count: int

    def describe(self):
        return {"schema": "ver35-core-import-policy-diagnostic-v1", "profile": "core-alloc-v1",
                "policy": "core-alloc-loaded-crate-names-v1",
                "projection": {"length": self.projection_length, "sha256": self.projection_sha256},
                "declaration_count": self.declaration_count, "loaded_crate_count": self.loaded_crate_count,
                "local_self_count": self.local_self_count, "unprojected_use_count": self.unprojected_use_count,
                "observation": "known-import-obligations-satisfied-data-only", "producer_origin": "not-authenticated",
                "source_binding": "not-established", "semantic_completeness": "not-established",
                "dependency_completeness": "not-established", "capability_verdict": "not-evaluated",
                "eligibility": "not-evaluated"}


def check_core_imports(payload):
    """Check only the closed core context; a data match never becomes purity.

    std loaded without a local binding still violates the policy. Conversely,
    core or self aliased as std does not mean that the std crate was loaded.
    An explicit declared std name cannot be cleared by inventing a renamed
    resolved table entry. Unknown dependencies remain refused, not blessed.
    """
    try:
        projection = decode_extern_projection(payload, profile="core-alloc-v1")
    except ExternError:
        raise ImportPolicyError("core import projection data is unsupported") from None
    names = tuple(row.name for row in projection.crates)
    if "std" in names or any(row.declared_name == "std" for row in projection.bindings):
        raise ImportPolicyError("core import snapshot contains a known standard-library obligation")
    if any(row.kind == "unresolved" for row in projection.bindings):
        raise ImportPolicyError("core import snapshot contains unresolved declarations")
    if any(name not in BASELINE for name in names) or len(set(names)) != len(names):
        raise ImportPolicyError("core import snapshot loaded crate baseline is unsupported")
    return ImportSnapshotCheck(len(projection.canonical), hashlib.sha256(projection.canonical).hexdigest(),
                               len(projection.bindings), len(names),
                               sum(row.kind == "local-self" for row in projection.bindings),
                               sum(row.kind == "use" for row in projection.inventory.definitions))
