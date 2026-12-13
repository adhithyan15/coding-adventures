"""Pinned opaque resources through a three-role byte reader, never a backend.

Expected version strings are policy data, not observations of a binary. The
application must later own this admission, bind the compiler's LLVM bytes and
check actual versions under isolation before processing profiles. VER35bp.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass

from ver35_json import JSONError, decode_json

CONTEXT = {"schema": "ver35-llvm-tool-pins-v1", "rust_version": "1.100.0",
           "compiler_commit": "0ef1bc386059596dada8fb65b50425aab2ea637a", "llvm_version": "23.1.5",
           "llvm_commit": "0a5579eb649d3634a9c30ac873300cc2944fa070", "target": "x86_64-unknown-linux-gnu"}
LIMITS = {"cov": 2*1024*1024, "profdata": 2*1024*1024, "llvm-library": 256*1024*1024}
MAX_PINS, MAX_TOTAL = 8*1024, 260*1024*1024


class LLVMToolsError(Exception):
    """Fixed refusal without policy/provider text, bytes or host paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def _policy(payload):
    try:
        value = decode_json(payload, max_bytes=MAX_PINS, max_depth=4, max_nodes=128)
    except JSONError:
        raise LLVMToolsError("LLVM tool pins are not bounded strict JSON") from None
    if (type(value) is not dict or set(value) != set(CONTEXT) | {"assets"}
            or any(value[key] != expected for key, expected in CONTEXT.items())):
        raise LLVMToolsError("LLVM tool pin profile differs")
    assets, total = value["assets"], 0
    if type(assets) is not dict or set(assets) != set(LIMITS):
        raise LLVMToolsError("LLVM tool roles are incomplete or unsupported")
    for role, pin in assets.items():
        if (type(pin) is not dict or set(pin) != {"length", "sha256"}
                or type(pin["length"]) is not int or not 0 < pin["length"] <= LIMITS[role]
                or type(pin["sha256"]) is not str or re.fullmatch(r"[0-9a-f]{64}", pin["sha256"]) is None):
            raise LLVMToolsError("LLVM tool role pin differs")
        total += pin["length"]
    if total > MAX_TOTAL:
        raise LLVMToolsError("LLVM tool declared aggregate exceeds bound")
    return assets


@dataclass(frozen=True)
class LLVMToolAsset:
    role: str
    payload: bytes


@dataclass(frozen=True)
class LLVMToolsSnapshot:
    assets: tuple[LLVMToolAsset, ...]
    catalog: bytes

    def describe(self):
        return {"schema": "ver35-llvm-tool-snapshot-v1", "catalog": json.loads(self.catalog),
                "identity": _identity(self.catalog), "trust": "caller-pinned-prebuilt-inputs",
                "tool_format_version": "not-validated", "tool_origin": "not-authenticated",
                "compiler_library_binding": "not-established", "processing": "not-performed",
                "measurement_status": "not-measured", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def admit_llvm_tools(pins, *, read_asset):
    if not callable(read_asset):
        raise LLVMToolsError("LLVM tool resource reader is required")
    expected = _policy(pins)
    assets, records = [], {}
    for role, pin in sorted(expected.items()):
        try:
            raw = read_asset(role, pin["length"])
        except Exception:  # noqa: BLE001 -- every injected-provider failure must refuse without leaking its text.
            # The provider is an explicit trust boundary. Its exception text
            # can contain paths/bytes; none may escape the public refusal.
            raise LLVMToolsError("LLVM tool resource reader refused") from None
        if type(raw) is not bytes or len(raw) != pin["length"] or _identity(raw) != pin:
            raise LLVMToolsError("LLVM tool resource identity differs")
        assets.append(LLVMToolAsset(role, raw))
        records[role] = pin
    catalog = json.dumps(CONTEXT | {"schema": "ver35-llvm-tool-snapshot-v1", "assets": records},
                         sort_keys=True, separators=(",", ":")).encode()
    return LLVMToolsSnapshot(tuple(assets), catalog)
