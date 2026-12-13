"""Two fixed version commands in the existing isolated compiler lifecycle.

This application owns opaque LLVM admission and reuses the compiler's single
matching shared-library copy. Expected observed banners and equal bytes do
not authenticate tools, interpret profiles or measure native code. VER35bq.
"""

from __future__ import annotations

import hashlib

import ver35_compiler_probe as compiler
from ver35_llvm_tools import LLVMToolsError
from ver35_llvm_tools_snapshot import snapshot_llvm_tools

LIBRARY = "opt/rust/lib/libLLVM.so.23.1-rust-1.100.0-stable"
EXECUTABLES = {"cov": "opt/coverage/bin/llvm-cov", "profdata": "opt/coverage/bin/llvm-profdata"}
CASES = ("llvm-profdata-version", "llvm-cov-version")


class LLVMProbeError(Exception):
    """Fixed refusal without native bytes, raw diagnostics or private paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def _stage(toolchain, run, snapshot, *, inputs=None):
    # Only this application's owned admission calls the private stage seam.
    # Reserve the two retained executable resources before compiler snapshot;
    # the exact shared-library role must already be the compiler's own copy.
    assets = {asset.role: asset.payload for asset in snapshot.assets}
    retained = {path: assets[role] for role, path in EXECUTABLES.items()}
    # Additional roles come only from the closed profile-processing assembler,
    # never public source/profile/command overrides. Defaults retain VER35bq.
    for path, raw in ({} if inputs is None else inputs).items():
        if path in retained:
            raise compiler.CompilerError("LLVM retained input roles collide")
        retained[path] = raw
    payloads, identities = compiler._toolchain_bundle(
        toolchain, run, input_files=len(retained), input_bytes=sum(map(len, retained.values())), profile="trusted-driver-build"
    )
    if (payloads.get(LIBRARY) != assets["llvm-library"]
            or identities.get("/" + LIBRARY) != _identity(assets["llvm-library"])):
        raise compiler.CompilerError("LLVM compiler library correspondence differs")
    for path, raw in retained.items():
        if path in payloads or len(payloads) >= compiler.MAX_FILES:
            raise compiler.CompilerError("LLVM tool staging collides or exceeds file limit")
        payloads[path] = raw
    if sum(map(len, payloads.values())) > compiler.MAX_BUNDLE:
        raise compiler.CompilerError("LLVM tool staging exceeds byte limit")
    return payloads, identities


def probe_llvm_versions(*, toolchain, llvm_pins, llvm_root, docker=None):
    try:
        snapshot = snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except LLVMToolsError:
        raise LLVMProbeError("LLVM tool input admission refused") from None
    try:
        result = compiler._compiler_session(toolchain, lambda root, run: _stage(root, run, snapshot), CASES, docker=docker)
    except compiler.CompilerError:
        raise LLVMProbeError("isolated LLVM version context refused") from None
    return {"schema": "ver35-llvm-version-probe-v1", "llvm_inputs": snapshot.describe(), **result,
            "compiler_library_correspondence": "exact-admitted-bytes", "version_banner": "expected-observed",
            "tool_origin": "not-authenticated", "processing": "not-performed", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "semantic_completeness": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
