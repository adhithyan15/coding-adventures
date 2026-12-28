"""A pinned closed source set is immutable data, never execution authority.

The expected manifest digest comes separately from the bytes being inspected.
Matching it constrains every fixed role's bytes; it does not authenticate the
caller, compiler, signer or source semantics. Filesystem/layout/build admission
belongs to later adapters. This core acquires no host backend. VER35ct.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass

from ver35_json import JSONError, decode_json

CONTEXT = {"schema": "ver35-producer-source-bundle-v1", "profile": "typed-statements-v1", "scope": "closed-producer-source-data",
           "compiler_commit": "0ef1bc386059596dada8fb65b50425aab2ea637a", "edition": "2021", "entry": "main.rs",
           "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
ROLES = (("main.rs", 64*1024), ("statements.rs", 16*1024))
MAX_BYTES, MAX_DEPTH, MAX_NODES, MAX_TOTAL = 4096, 4, 128, 80*1024


class SourceBundleError(Exception):
    """Fixed refusal without source text, private member names or local paths."""


def _fields(value, fields):
    if type(value) is not dict or set(value) != set(fields):
        raise SourceBundleError("producer source fields differ")


def _sha(value):
    if type(value) is not str or re.fullmatch(r"[0-9a-f]{64}", value) is None:
        raise SourceBundleError("producer source SHA256 differs")
    return value


def _length(value, maximum):
    if type(value) is not int or not 1 <= value <= maximum:
        raise SourceBundleError("producer source length exceeds bounds")
    return value


@dataclass(frozen=True)
class SourceMember:
    name: str
    payload: bytes
    sha256: str


@dataclass(frozen=True)
class SourceBundle:
    canonical: bytes
    members: tuple[SourceMember, ...]

    def describe(self):
        return {"schema": "ver35-producer-source-bundle-diagnostic-v1", "profile": "typed-statements-v1", "scope": "source-bytes-data-only",
                "identity": {"length": len(self.canonical), "sha256": hashlib.sha256(self.canonical).hexdigest()},
                "members": [{"name": row.name, "length": len(row.payload), "sha256": row.sha256} for row in self.members],
                "member_count": len(self.members), "total_length": sum(len(row.payload) for row in self.members),
                "external_pin": "matched-data-only", "source_semantics": "not-established", "source_correspondence": "not-established",
                "physical_layout": "not-established", "compiler_read_completeness": "not-established", "build_receipt": "not-authenticated",
                "producer_origin": "not-authenticated", "effect_closure": "not-established",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_source_bundle(manifest, sources, *, expected_sha256):
    expected = _sha(expected_sha256)
    try:
        value = decode_json(manifest, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
    except JSONError:
        raise SourceBundleError("producer source manifest JSON refused") from None
    if hashlib.sha256(manifest).hexdigest() != expected:
        raise SourceBundleError("producer source external pin differs")
    _fields(value, CONTEXT.keys() | {"members", "total_length"})
    if any(type(value[key]) is not str or value[key] != expected for key, expected in CONTEXT.items()):
        raise SourceBundleError("producer source fixed context differs")
    names = {name for name, _ in ROLES}
    if type(sources) is not dict or any(type(name) is not str for name in sources) or set(sources) != names:
        raise SourceBundleError("producer source member roles differ")
    rows = value["members"]
    if type(rows) is not list or len(rows) != len(ROLES):
        raise SourceBundleError("producer source manifest member coverage differs")
    total = _length(value["total_length"], MAX_TOTAL)
    members, digests = [], set()
    for row, (name, maximum) in zip(rows, ROLES, strict=True):
        _fields(row, ("name", "length", "sha256"))
        if type(row["name"]) is not str or row["name"] != name:
            raise SourceBundleError("producer source manifest role order differs")
        length, digest = _length(row["length"], maximum), _sha(row["sha256"])
        raw = sources[name]
        if type(raw) is not bytes or not 1 <= len(raw) <= maximum or b"\x00" in raw:
            raise SourceBundleError("producer source bytes exceed profile bounds")
        try:
            raw.decode("utf-8", errors="strict")
        except UnicodeError:
            raise SourceBundleError("producer source text encoding differs") from None
        actual = hashlib.sha256(raw).hexdigest()
        if len(raw) != length or actual != digest or actual in digests:
            raise SourceBundleError("producer source member identity differs or collides")
        digests.add(actual)
        members.append(SourceMember(name, raw, actual))
    if sum(len(row.payload) for row in members) != total:
        raise SourceBundleError("producer source aggregate length differs")
    canonical = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("ascii")+b"\n"
    if canonical != manifest:
        raise SourceBundleError("producer source manifest encoding is noncanonical")
    return SourceBundle(canonical, tuple(members))
