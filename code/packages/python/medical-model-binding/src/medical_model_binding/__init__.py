"""Bind audited and exported model/grounding bytes before opening final inputs."""

import json
from dataclasses import dataclass
from hashlib import sha256
from math import isfinite


def _object(pairs):
    result = {}
    for k, v in pairs:
        if k in result:
            raise ValueError("duplicate JSON key")
        result[k] = v
    return result


def _constant(_):
    raise ValueError("nonfinite JSON constant")


def _float(raw):
    value = float(raw)
    if not isfinite(value):
        raise ValueError("nonfinite JSON number")
    return value


def canonical(value):
    return (
        json.dumps(
            value,
            sort_keys=True,
            ensure_ascii=False,
            allow_nan=False,
            separators=(",", ":"),
        )
        + "\n"
    ).encode("utf-8")


def digest(raw):
    return sha256(raw).hexdigest()


def document(raw, limit):
    if type(raw) is not bytes or not 1 <= len(raw) <= limit:
        raise ValueError("artifact byte budget exceeded")
    value = json.loads(
        raw.decode("utf-8"),
        object_pairs_hook=_object,
        parse_float=_float,
        parse_constant=_constant,
    )
    if type(value) is not dict:
        raise ValueError("artifact JSON object required")
    return value


@dataclass(frozen=True)
class ArtifactIdentity:
    manifest_sha256: str
    canonical_manifest_sha256: str
    weights_sha256: str
    canonical_grounding_sha256: str


@dataclass(frozen=True)
class ArtifactTicket:
    manifest_sha256: str
    weights_sha256: str
    grounding_raw_sha256: str
    grounding_canonical_sha256: str
    selected_step: int
    selected_threshold: float


def bind_exports(
    parent, candidate, checkpoint, threshold, model_info, expected, *, parent_manifest_raw
):
    if (
        type(checkpoint.step) is not int
        or not 1 <= checkpoint.step <= 2**53 - 1
        or type(threshold) not in (int, float)
        or not isfinite(threshold)
        or not 0 <= threshold <= 1
    ):
        raise ValueError("independent finite selected step/threshold required")
    if (
        type(model_info) is not dict
        or len(model_info) != 3
        or set(model_info) != {"manifest", "weights", "grounding"}
    ):
        raise ValueError("closed explicit deployment artifact bytes required")
    manifest = document(model_info["manifest"], 1024 * 1024)
    table = document(model_info["grounding"], 1024 * 1024)
    weights = model_info["weights"]
    if (
        type(weights) is not bytes
        or not 1 <= len(weights) <= 64 * 1024 * 1024
        or type(checkpoint.state.model) is not bytes
        or not 1 <= len(checkpoint.state.model) <= 64 * 1024 * 1024
        or weights != checkpoint.state.model
    ):
        raise ValueError("deployment weights differ from selected checkpoint bytes")
    observed = candidate.artifact_identity()
    reference = parent.artifact_identity()
    if type(observed) is not ArtifactIdentity or type(reference) is not ArtifactIdentity:
        raise ValueError("source-bound model artifact identity service required")
    parent_document = document(parent_manifest_raw, 1024 * 1024)
    if (
        digest(parent_manifest_raw) != expected["parent_manifest_sha256"]
        or digest(parent_manifest_raw) != reference.manifest_sha256
        or digest(canonical(parent_document)) != reference.canonical_manifest_sha256
        or parent_document != parent.manifest
    ):
        raise ValueError("parent manifest differs from pinned audited bytes")
    table_hash = digest(canonical(table))
    if (
        digest(model_info["grounding"]) != expected["grounding_raw_sha256"]
        or table_hash != expected["grounding_canonical_sha256"]
        or reference.canonical_grounding_sha256 != table_hash
        or observed.canonical_grounding_sha256 != table_hash
        or canonical(parent.table) != canonical(table)
        or canonical(candidate.table) != canonical(table)
    ):
        raise ValueError("parent/candidate/frozen/deployed grounding differs")
    if (
        digest(model_info["manifest"]) != observed.manifest_sha256
        or digest(canonical(manifest)) != observed.canonical_manifest_sha256
        or manifest != candidate.manifest
        or digest(weights) != observed.weights_sha256
        or digest(weights) != candidate.manifest["weights_sha256"]
        or reference.weights_sha256 != expected["parent_weights_sha256"]
        or parent.manifest["weights_sha256"] != reference.weights_sha256
        or candidate.manifest["training"]["selected_threshold"] != threshold
        or type(candidate.manifest["training"]["selected_threshold"]) not in (int, float)
        or candidate.manifest["training"]["steps"] != checkpoint.step
        or type(candidate.manifest["training"]["steps"]) is not int
        or any(
            candidate.manifest[key] != parent.manifest[key]
            for key in (
                "version",
                "architecture",
                "config",
                "schema",
                "parameter_count",
            )
        )
        or parent.config != candidate.config
        or parent.vocabulary != candidate.vocabulary
    ):
        raise ValueError("exported model/schema/threshold differs from audited selected artifact")
    return ArtifactTicket(
        digest(model_info["manifest"]),
        digest(weights),
        digest(model_info["grounding"]),
        table_hash,
        checkpoint.step,
        threshold,
    )
