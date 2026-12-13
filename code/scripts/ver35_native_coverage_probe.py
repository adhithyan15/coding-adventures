"""Measure only fixed instrumented source fixtures using isolated LLVM tools.

The application owns current source, builds, raw profiles and tool admissions.
Native profiles/ELF coverage are interpreted only inside the existing bounded
offline lifecycle. The host receives a small LCOV summary for a pure decoder;
production coverage, semantic honesty and release approval stay separate.
VER35br.
"""

from __future__ import annotations

import hashlib

import ver35_definition_coverage as capture
import ver35_llvm_probe as versions
from ver35_candidate import CandidateError, _read_identity
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream
from ver35_llvm_tools import LLVMToolsError
from ver35_llvm_tools_snapshot import snapshot_llvm_tools
from ver35_native_coverage_summary import CoverageSummaryError, decode_native_coverage

compiler, builder = capture.compiler, capture.builder
MERGE_CASES = ("llvm-profile-merge", "llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed")
MAX_PROFILES = 2*1024*1024


class NativeCoverageError(Exception):
    """Fixed refusal without native/profile/source bytes or private paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def probe_native_coverage(*, toolchain, metadata_pins, support_pins, source_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source_id, source = _read_identity(builder.DEFINITION_SOURCE, builder.MAX_SOURCE, collect=True)
        if source_id["sha256"] != source_sha256:
            raise NativeCoverageError("native coverage source identity differs")
        snapshot = snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (CandidateError, LLVMToolsError, OSError, ValueError, TypeError):
        raise NativeCoverageError("native coverage input admission refused") from None
    try:
        versioned = versions.probe_llvm_versions(toolchain=toolchain, llvm_pins=llvm_pins, llvm_root=llvm_root, docker=docker)
        captured = capture.probe_definition_coverage(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                    source_sha256=source_sha256, docker=docker)
        built = captured["build"]
        driver = capture._native(built, instrumented=True)
        library = next(asset.payload for asset in snapshot.assets if asset.role == "llvm-library")
        if (snapshot.describe() != versioned["llvm_inputs"] or built["source"] != source_id
                or _identity(driver) != captured["driver"] or not versioned["tools"]
                or any(identity != built["tools"].get(name) for name, identity in versioned["tools"].items())
                or built["tools"]["/" + versions.LIBRARY] != _identity(library)):
            raise NativeCoverageError("native coverage owned source or tool context differs")
        profiles, total = {}, 0
        for name in capture.production.FIXTURES:
            case = "definition-driver-"+name
            if captured["runtime"][name]["tools"] != versioned["tools"]:
                raise NativeCoverageError("native coverage fixture runtime context differs")
            raw = _stream(captured["runtime"][name]["coverage_profiles"][case]["raw_profile"], 512*1024)
            total += len(raw)
            if not raw or total > MAX_PROFILES:
                raise NativeCoverageError("native coverage raw profile budget differs")
            profiles["input/profiles/"+name+".profraw"] = raw
    except (versions.LLVMProbeError, capture.DefinitionCoverageError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise NativeCoverageError("native coverage owned fixture admission refused") from None
    try:
        merge_inputs = profiles | {"input/profiles/malformed.profraw": b"\0"}
        merged = compiler._compiler_session(toolchain, lambda root, run: versions._stage(root, run, snapshot, inputs=merge_inputs),
                                            MERGE_CASES, docker=docker)
        if merged["tools"] != versioned["tools"]:
            raise NativeCoverageError("native coverage merge runtime context differs")
        profile = _stream(merged["cases"][MERGE_CASES[0]]["streams"]["artifact"], compiler.MAX_CAPTURE)
        export_inputs = {"input/merged.profdata": profile, "input/definition-driver.coverage": driver, "input/definition-driver.rs": source}
        exported = compiler._compiler_session(toolchain, lambda root, run: versions._stage(root, run, snapshot, inputs=export_inputs),
                                              ("llvm-coverage-export",), docker=docker)
        if exported["tools"] != versioned["tools"]:
            raise NativeCoverageError("native coverage export runtime context differs")
        payload = _stream(exported["cases"]["llvm-coverage-export"]["streams"]["stdout"], 1024)
        summary = decode_native_coverage(payload, source=source)
    except (compiler.CompilerError, CaptureError, CoverageSummaryError, KeyError, ValueError, TypeError):
        raise NativeCoverageError("isolated native coverage processing refused") from None
    return {"schema": "ver35-native-coverage-probe-v1", "versions": versioned, "fixtures": captured,
            "merge": merged, "export": exported, "coverage": summary.describe(),
            "measurement_status": "measured-instrumented-source-fixtures", "measurement_origin": "local-tools-not-authenticated",
            "production_artifact_coverage": "not-established", "semantic_completeness": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
