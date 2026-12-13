"""Explicit host application adapter for three fixed opaque LLVM resources.

The pure core receives a scoped role reader, with no host path or fallback.
This adapter only reads retained bytes through the existing descriptor-safe
reader. No native loader, process or profile parser is used. VER35bp.
"""

from __future__ import annotations

from pathlib import Path

from ver35_candidate import CandidateError, _read_identity
from ver35_llvm_tools import LIMITS, MAX_PINS, LLVMToolsError, admit_llvm_tools

FILES = {"cov": "bin/llvm-cov", "profdata": "bin/llvm-profdata",
         "llvm-library": "lib/libLLVM.so.23.1-rust-1.100.0-stable"}


def _asset_reader(root):
    if (type(root) is not str or len(root) > 4096 or any(ord(char) < 32 or ord(char) == 127 for char in root)
            or not Path(root).is_absolute() or root.startswith("//") or str(Path(root)) != root
            or ".." in Path(root).parts):
        raise LLVMToolsError("LLVM tool resource root is unsupported")
    def read(role, limit):
        if (type(role) is not str or role not in FILES or type(limit) is not int
                or not 0 < limit <= LIMITS[role]):
            raise LLVMToolsError("LLVM tool resource scope differs")
        try:
            _, raw = _read_identity(Path(root)/FILES[role], limit, collect=True)
        except (CandidateError, OSError, ValueError, TypeError):
            raise LLVMToolsError("LLVM tool host resource read refused") from None
        return raw
    return read


def snapshot_llvm_tools(pins, *, artifact_root):
    try:
        _, payload = _read_identity(Path(pins), MAX_PINS, collect=True)
    except (CandidateError, OSError, ValueError, TypeError):
        raise LLVMToolsError("LLVM tool host pins read refused") from None
    return admit_llvm_tools(payload, read_asset=_asset_reader(artifact_root))
