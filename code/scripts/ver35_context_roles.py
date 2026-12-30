"""Original context-role byte correspondence, never execution authority.

Sixteen opaque preimages stay distinct even when their bytes coincide. The
application owns provenance and CAS reads; this receiver merely checks a small
inert DATA profile. No tool, path, store, loader or native provider is acquired.
VER35eu. CAS02 supplies the existing digest/algorithm types, not a new hash API.
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from types import MappingProxyType

from coding_adventures_content_addressable_storage.core import Digest, HashAlgorithm
from ver35_json import decode_json

ROLES = ("source-archive", "source-members", "capability-declaration", "generated-interfaces",
         "sdk-archive", "sdk-distribution", "sdk-launcher", "production-context", "production-product",
         "instrumented-context", "instrumented-product", "profile", "analysis", "policy", "observation", "proof")
CONTEXT = MappingProxyType({"schema": "ver35-context-roles-v1", "profile": "bounded-inert-context-data-v1",
           "scope": "byte-role-correspondence-only", "origin": "not-authenticated",
           "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"})
MAX_ROLE, MAX_TOTAL = 65536, 524288


class ContextRoleError(Exception):
    """Fixed refusal; neither input text nor caught provider errors escape."""


def _require(condition):
    if not condition:
        raise ContextRoleError("context role DATA refused")


def _length(value, maximum):
    _require(type(value) is int and 1 <= value <= maximum)
    return value


@dataclass(frozen=True)
class ContextRole:
    role: str
    payload: bytes
    address: Digest


@dataclass(frozen=True)
class ContextRoles:
    manifest: bytes
    address: Digest
    members: tuple[ContextRole, ...]

    def describe(self):
        # Fresh summaries contain no role preimages or producer pass flags.
        return {**CONTEXT, "status": "data-only",
                "manifest": {"algorithm": self.address.algorithm, "digest": self.address.hex, "length": len(self.manifest)},
                "members": [{"role": row.role, "length": len(row.payload), "algorithm": row.address.algorithm, "digest": row.address.hex}
                            for row in self.members],
                "total_length": sum(len(row.payload) for row in self.members),
                **dict.fromkeys(("archive_member_binding", "managed_installation", "source_closure", "invocation_correspondence",
                                 "complete_effects", "consumer_enforcement", "first_instruction_observation"), "not-established")}


def _admit(manifest, payloads, expected_manifest, algorithm):
    # Native type checks precede equality/provider calls. CAS identity does not
    # establish an independently trusted expected pin or managed installation.
    _require(type(expected_manifest) is Digest and type(expected_manifest.algorithm) is str
             and expected_manifest.algorithm == "sha256" and len(expected_manifest.value) == 32)
    _require(type(algorithm) is HashAlgorithm and type(algorithm.name) is str and algorithm.name == "sha256"
             and type(algorithm.digest_size) is int and algorithm.digest_size == 32)
    _require(type(payloads) is tuple and len(payloads) == len(ROLES))
    value = decode_json(manifest, max_bytes=16384, max_depth=4, max_nodes=512)
    _require(type(value) is dict and value.keys() == CONTEXT.keys() | {"members", "total_length"})
    _require(all(type(value[key]) is str and value[key] == expected for key, expected in CONTEXT.items()))
    rows = value["members"]
    _require(type(rows) is list and len(rows) == len(ROLES))
    total = _length(value["total_length"], MAX_TOTAL)
    ledger, actual_total = [], 0
    for row, role, payload in zip(rows, ROLES, payloads, strict=True):
        _require(type(row) is dict and row.keys() == {"role", "length", "algorithm", "digest"})
        _require(type(row["role"]) is str and row["role"] == role
                 and type(row["algorithm"]) is str and row["algorithm"] == "sha256")
        length = _length(row["length"], MAX_ROLE)
        _require(type(row["digest"]) is str and re.fullmatch(r"[0-9a-f]{64}", row["digest"]) is not None)
        _require(type(payload) is bytes and 1 <= len(payload) <= MAX_ROLE and len(payload) == length)
        actual_total += length
        _require(actual_total <= MAX_TOTAL)
        ledger.append((role, payload, Digest.from_hex("sha256", row["digest"])))
    _require(actual_total == total)
    canonical = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii") + b"\n"
    _require(canonical == manifest)
    # Only now may the explicitly injected pure algorithm see any bytes. A
    # malformed final row cannot cause earlier provider work or partial output.
    _require(algorithm.digest(manifest) == expected_manifest)
    for _, payload, address in ledger:
        _require(algorithm.digest(payload) == address)
    return ContextRoles(manifest, expected_manifest, tuple(ContextRole(*row) for row in ledger))


def admit_context_roles(manifest, payloads, *, expected_manifest, algorithm):
    try:
        return _admit(manifest, payloads, expected_manifest, algorithm)
    except Exception:  # noqa: BLE001, S110 — arbitrary injected failures must be private
        # Deliberately leave the handler before raising. `from None` inside it
        # suppresses rendering, but still retains the private provider context.
        pass
    raise ContextRoleError("context role DATA refused")
