"""Measure thirty-eight owned fixed native fixture profiles in isolated roots.

Earlier four/nine/nineteen entry points remain unchanged. This application owns its
source, versions, production/instrumented capture, merge and separate exports.
It accepts no restored report/native/profile/source override. Passive bounded
ELF/pure LCOV admission is host-side; LLVM native parsing is isolated. VER35ch.
"""

from __future__ import annotations

import hashlib

import ver35_llvm_probe as versions
import ver35_resolver_coverage as capture
from ver35_candidate import CandidateError, _read_identity
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream
from ver35_llvm_tools import LLVMToolsError
from ver35_llvm_tools_snapshot import snapshot_llvm_tools
from ver35_native_coverage_lines import NativeLinesError, decode_llvm_file_lines
from ver35_native_coverage_summary import CoverageSummaryError, decode_native_coverage

compiler, builder = capture.compiler, capture.builder
CASES = ("definition-driver-valid", "definition-driver-unsupported", "definition-driver-type-error", "definition-driver-argument-error",
         "typed-mir-valid", "typed-mir-unsupported", "typed-mir-type-error", "typed-mir-definition-budget", "typed-mir-json-type-error",
         "source-map-valid", "source-map-unsupported", "source-map-hash-control", "source-map-byte-budget", "source-map-type-error",
         "extern-valid", "extern-unsupported", "extern-type-error", "source-map-json-type-error", "extern-json-type-error",
         "loader-valid", "loader-text-denied", "loader-binary-denied", "loader-string-denied", "loader-budget", "loader-type-error",
         "loader-source-budget", "use-valid", "use-std", "use-unknown", "use-unsupported", "use-budget", "use-type-error",
         "module-valid", "module-std", "module-ambiguous", "module-unsupported", "module-budget", "module-type-error")
MERGE = "llvm-profile-merge-resolver"
MERGE_CASES = (MERGE, "llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed")
MAX_PROFILES = 2*1024*1024


class ResolverMeasurementError(Exception):
    """Fixed refusal without native/profile/source/report bytes or host paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def _profiles(captured, tools):
    if captured["schema"] != "ver35-resolver-coverage-probe-v1" or set(captured["runtime"]) != set(CASES):
        raise ResolverMeasurementError("resolver measurement capture role or cardinality differs")
    profiles, total = {}, 0
    for case in CASES:
        run = captured["runtime"][case]
        if (run["schema"] != "ver35-instrumented-resolver-session-v1" or run["capture_mode"] != "resolver-coverage"
                or set(run["coverage_profiles"]) != {case} or set(run["cases"]) != {case}
                or set(run["invocations"]) != {case} or run["invocations"][case] != list(compiler._profile_argv(case))
                or run["tools"] != tools):
            raise ResolverMeasurementError("resolver measurement fixture profile context differs")
        raw = _stream(run["coverage_profiles"][case]["raw_profile"], 512*1024)
        total += len(raw)
        if not raw or total > MAX_PROFILES:
            raise ResolverMeasurementError("resolver measurement profile budget differs")
        profiles["input/profiles/"+case+".profraw"] = raw
    return profiles


def probe_resolver_native_coverage(*, toolchain, metadata_pins, support_pins, source_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source_id, source = _read_identity(builder.DEFINITION_SOURCE, builder.MAX_SOURCE, collect=True)
        if source_id["sha256"] != source_sha256:
            raise ResolverMeasurementError("resolver measurement source identity differs")
        snapshot = snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (CandidateError, LLVMToolsError, OSError, ValueError, TypeError):
        raise ResolverMeasurementError("resolver measurement input admission refused") from None
    try:
        versioned = versions.probe_llvm_versions(toolchain=toolchain, llvm_pins=llvm_pins, llvm_root=llvm_root, docker=docker)
        captured = capture.probe_resolver_coverage(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                             source_sha256=source_sha256, docker=docker)
        built = captured["build"]
        driver = capture._native(built, instrumented=True)
        library = next(asset.payload for asset in snapshot.assets if asset.role == "llvm-library")
        if (snapshot.describe() != versioned["llvm_inputs"] or built["source"] != source_id
                or _identity(driver) != captured["driver"] or not versioned["tools"]
                or any(identity != built["tools"].get(name) for name, identity in versioned["tools"].items())
                or built["tools"]["/"+versions.LIBRARY] != _identity(library)):
            raise ResolverMeasurementError("resolver measurement owned source or tool context differs")
        profiles = _profiles(captured, versioned["tools"])
    except (versions.LLVMProbeError, capture.ResolverCoverageError, capture.DefinitionCoverageError, CaptureError,
            NativeError, KeyError, ValueError, TypeError):
        raise ResolverMeasurementError("resolver measurement owned capture admission refused") from None
    try:
        # The alias exists only to preserve the original mixed-control argv.
        # The positive merger explicitly lists thirty-eight named paths and omits it.
        inputs = profiles | {"input/profiles/valid.profraw": profiles["input/profiles/definition-driver-valid.profraw"],
                             "input/profiles/malformed.profraw": b"\0"}
        merged = compiler._compiler_session(toolchain, lambda root, run: versions._stage(root, run, snapshot, inputs=inputs),
                                            MERGE_CASES, docker=docker)
        if merged["tools"] != versioned["tools"]:
            raise ResolverMeasurementError("resolver measurement merge context differs")
        profile = _stream(merged["cases"][MERGE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        export_inputs = {"input/merged.profdata": profile, "input/definition-driver.coverage": driver, "input/definition-driver.rs": source}
        exported = {}
        for case in ("llvm-coverage-export", "llvm-coverage-lines"):
            result = compiler._compiler_session(toolchain, lambda root, run: versions._stage(root, run, snapshot, inputs=export_inputs),
                                                (case,), docker=docker)
            if result["tools"] != versioned["tools"]:
                raise ResolverMeasurementError("resolver measurement export context differs")
            exported[case] = result
        summary_raw = _stream(exported["llvm-coverage-export"]["cases"]["llvm-coverage-export"]["streams"]["stdout"], 1024)
        line_raw = _stream(exported["llvm-coverage-lines"]["cases"]["llvm-coverage-lines"]["streams"]["stdout"], 256*1024)
        summary = decode_native_coverage(summary_raw, source=source)
        lines = decode_llvm_file_lines(line_raw, source=source)
        if lines.summary.summary != summary_raw:
            raise ResolverMeasurementError("resolver measurement normalized summaries differ")
    except (compiler.CompilerError, CaptureError, CoverageSummaryError, NativeLinesError, KeyError, ValueError, TypeError):
        raise ResolverMeasurementError("isolated resolver measurement processing refused") from None
    return {"schema": "ver35-native-resolver-coverage-probe-v1", "versions": versioned, "fixtures": captured,
            "merge": merged, "exports": exported, "coverage": summary.describe(), "lines": lines.describe(),
            "summary_correspondence": "exact-normalized-bytes", "measurement_status": "measured-instrumented-fixed-resolver-fixtures",
            "mapping_completeness": "not-established", "summary_reconciliation": "not-established",
            "measurement_origin": "local-tools-not-authenticated", "production_artifact_coverage": "not-established",
            "semantic_completeness": "not-established", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
