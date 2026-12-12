"""Snapshot caller-pinned prebuilt validator inputs, never source authentication.

The fixed asset set and expected hashes are application policy, not package
claims. This read-only adapter returns actual immutable bytes plus path-free
identities. It never runs Cargo, decodes Rust metadata or loads native code.
Contract: VER35q-validator-support-snapshot.md.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ver35_candidate import CandidateError, _read_identity

PIN_SCHEMA = "ver35-validator-support-pins-v1"
SCHEMA = "ver35-validator-support-v1"
TARGET = "x86_64-unknown-linux-gnu"
MAX_PINS = 64 * 1024
MAX_LIBRARY = 64 * 1024 * 1024
MAX_TOTAL = 128 * 1024 * 1024
MAX_HARNESS = 256 * 1024
HARNESS = Path(__file__).resolve().parents[2] / "code/packages/rust/wasm-leb128/tests/runtime_capability.rs"
ROLES = frozenset((
    "memchr", "aho_corasick", "regex_syntax", "serde_core", "regex_automata", "zmij", "graph", "itoa",
    "directed_graph", "regex", "coding_adventures_bounded_json", "serde_json", "state_machine",
    "read_write_separation", "url_parser", "grammar_tools", "coding_adventures_zeroize", "lexer",
    "coding_adventures_sha256", "parser", "coding_adventures_json_lexer", "libc", "coding_adventures_json_parser",
    "coding_adventures_json_value", "capability_cage", "operation_primitives", "capability_os_sandbox",
    "capability_runtime_conformance",
))


class SupportError(Exception):
    """Fixed refusal without raw input data or local paths."""


def _canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")


def _pairs(items):
    result = {}
    for key, value in items:
        if key in result:
            raise SupportError("support pins contain duplicate fields")
        result[key] = value
    return result


def _constant(_):
    raise SupportError("support pins contain nonfinite values")


def _sha(value):
    if type(value) is not str or not re.fullmatch(r"[0-9a-f]{64}", value):
        raise SupportError("support pin digest is invalid")
    return value


def _catalog(payload):
    try:
        value = json.loads(payload.decode("utf-8"), object_pairs_hook=_pairs, parse_constant=_constant)
    except (UnicodeError, ValueError, RecursionError):
        raise SupportError("support pins are not bounded strict JSON") from None
    if (type(value) is not dict or set(value) != {"schema", "target", "rust_version", "artifact_root", "harness_sha256", "libraries"}
            or value["schema"] != PIN_SCHEMA or value["target"] != TARGET or value["rust_version"] != "1.100.0"):
        raise SupportError("support pins profile is unsupported")
    root = value["artifact_root"]
    if (type(root) is not str or len(root) > 4096 or any(ord(char) < 32 for char in root)
            or not Path(root).is_absolute() or not Path(root).is_dir()):
        raise SupportError("trusted support root is unavailable")
    _sha(value["harness_sha256"])
    libraries = value["libraries"]
    if type(libraries) is not dict or set(libraries) != ROLES:
        raise SupportError("support asset role set is incomplete or unsupported")
    for role, pin in libraries.items():
        if type(pin) is not dict or set(pin) != {"path", "sha256"}:
            raise SupportError("support asset pin fields are unsupported")
        _sha(pin["sha256"])
        path = pin["path"]
        if (type(path) is not str or not path.isascii() or len(path) > 1024 or "\\" in path
                or any(ord(char) < 32 for char in path) or len(path.split("/")) > 16
                or any(part in ("", ".", "..") for part in path.split("/"))
                or re.fullmatch(r"lib" + re.escape(role) + r"-[0-9a-f]{16}\.rlib", path.split("/")[-1]) is None):
            raise SupportError("support asset path is unsupported")
    return value


@dataclass(frozen=True)
class SupportAsset:
    role: str
    filename: str
    payload: bytes


@dataclass(frozen=True)
class SupportSnapshot:
    harness: bytes
    libraries: tuple[SupportAsset, ...]
    catalog: bytes

    def describe(self):
        return {"schema": SCHEMA, "eligibility": "not-evaluated", "source_binding": "not-established",
                "trust": "caller-pinned-prebuilt-inputs",
                "identity": {"sha256": hashlib.sha256(self.catalog).hexdigest(), "length": len(self.catalog)},
                "catalog": json.loads(self.catalog)}


def snapshot_validator_support(pins):
    try:
        _, payload = _read_identity(Path(pins), MAX_PINS, collect=True)
        value = _catalog(payload)
        harness_id, harness = _read_identity(HARNESS, MAX_HARNESS, collect=True)
        if harness_id["sha256"] != value["harness_sha256"]:
            raise SupportError("trusted harness source identity differs")
        assets, records, total = [], [], 0
        for role, pin in sorted(value["libraries"].items()):
            path = Path(value["artifact_root"]).joinpath(*pin["path"].split("/"))
            identity, source = _read_identity(path, min(MAX_LIBRARY, MAX_TOTAL-total), collect=True)
            total += identity["length"]
            if identity["sha256"] != pin["sha256"] or len(source) < 256 or not source.startswith(b"!<arch>\n"):
                raise SupportError("support asset identity or format differs")
            filename = path.name
            assets.append(SupportAsset(role, filename, source))
            records.append({"role": role, "file": filename, **identity})
    except (CandidateError, OSError, ValueError, TypeError):
        raise SupportError("trusted support snapshot refused") from None
    catalog = _canonical({"schema": SCHEMA, "target": TARGET, "rust_version": "1.100.0",
                          "harness": {"file": "runtime_capability.rs", **harness_id}, "libraries": records})
    return SupportSnapshot(harness, tuple(assets), catalog)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pins", required=True, help="caller-trusted expected support pin record")
    args = parser.parse_args(argv)
    try:
        result = snapshot_validator_support(args.pins).describe()
    except SupportError as error:
        print(json.dumps({"schema": SCHEMA, "eligibility": "not-evaluated", "source_binding": "not-established",
                          "status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
