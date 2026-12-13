"""Bind a fixed isolated mapped-line export to an owned source summary.

The original summary application retains its seventeen-frame behavior. This
entry owns that complete fresh run, re-admits its retained inputs and adds one
separately cleaned detailed export. Reported source gaps never qualify the
production artifact or arbitrary effects. VER35bt.
"""

from __future__ import annotations

import hashlib

import ver35_native_coverage_probe as summary
from ver35_candidate import CandidateError, _read_identity
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream
from ver35_llvm_tools import LLVMToolsError
from ver35_llvm_tools_snapshot import snapshot_llvm_tools
from ver35_native_coverage_lines import NativeLinesError, decode_llvm_file_lines

compiler, builder = summary.compiler, summary.builder
CASE = "llvm-coverage-lines"


class NativeLineProbeError(Exception):
    """Fixed refusal without report/profile/native/source text or host paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def probe_native_lines(*, toolchain, metadata_pins, support_pins, source_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source_id, source = _read_identity(builder.DEFINITION_SOURCE, builder.MAX_SOURCE, collect=True)
        if source_id["sha256"] != source_sha256:
            raise NativeLineProbeError("native line source identity differs")
        snapshot = snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (CandidateError, LLVMToolsError, OSError, ValueError, TypeError):
        raise NativeLineProbeError("native line input admission refused") from None
    try:
        measured = summary.probe_native_coverage(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                source_sha256=source_sha256, llvm_pins=llvm_pins, llvm_root=llvm_root, docker=docker)
        captured, versioned = measured["fixtures"], measured["versions"]
        driver = summary.capture._native(captured["build"], instrumented=True)
        profile = _stream(measured["merge"]["cases"]["llvm-profile-merge"]["streams"]["artifact"], compiler.MAX_CAPTURE)
        if (not profile or snapshot.describe() != versioned["llvm_inputs"]
                or captured["build"]["source"] != source_id or _identity(driver) != captured["driver"]):
            raise NativeLineProbeError("native line owned context differs")
    except (summary.NativeCoverageError, summary.capture.DefinitionCoverageError, NativeError, CaptureError, KeyError, ValueError, TypeError):
        raise NativeLineProbeError("native line summary admission refused") from None
    try:
        inputs = {"input/merged.profdata": profile, "input/definition-driver.coverage": driver, "input/definition-driver.rs": source}
        exported = compiler._compiler_session(toolchain, lambda root, run: summary.versions._stage(root, run, snapshot, inputs=inputs),
                                              (CASE,), docker=docker)
        if exported["tools"] != versioned["tools"]:
            raise NativeLineProbeError("native line runtime context differs")
        raw = _stream(exported["cases"][CASE]["streams"]["stdout"], 256*1024)
        lines = decode_llvm_file_lines(raw, source=source)
        original = _stream(measured["export"]["cases"]["llvm-coverage-export"]["streams"]["stdout"], 1024)
        if lines.summary.summary != original:
            raise NativeLineProbeError("native line normalized summary differs")
    except (compiler.CompilerError, CaptureError, NativeLinesError, KeyError, ValueError, TypeError):
        raise NativeLineProbeError("isolated native line export refused") from None
    return {"schema": "ver35-native-line-probe-v1", "summary": measured, "export": exported, "lines": lines.describe(),
            "summary_correspondence": "exact-normalized-bytes", "measurement_status": "measured-instrumented-source-lines",
            "mapping_completeness": "not-established", "summary_reconciliation": "not-established",
            "measurement_origin": "local-tools-not-authenticated", "production_artifact_coverage": "not-established",
            "semantic_completeness": "not-established", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
