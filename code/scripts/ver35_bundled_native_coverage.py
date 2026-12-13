"""Own thirty isolated frames; reported coverage still leaves mapping gaps.

Every source/native/profile/tool byte role comes from this invocation's closed
owners. LLVM parses native formats only inside the existing offline roots.
Matching normalized exports is correspondence, never authenticated semantics
or production/SDK/effect/eligibility coverage. VER35db.
"""

from __future__ import annotations

import copy

import ver35_bundled_coverage_data as data
import ver35_llvm_probe as llvm
import ver35_statement_coverage as capture
from ver35_llvm_tools import LLVMToolsError
from ver35_llvm_tools_snapshot import snapshot_llvm_tools

compiler, builder, sources = capture.compiler, capture.builder, capture.sources
_identity, _stream = capture._identity, capture._stream
MERGE = compiler.BUNDLED_LLVM_MERGE
MERGE_CASES = (MERGE, "llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed")
EXPORTS = ("llvm-bundled-coverage-export", "llvm-bundled-coverage-lines")
MAX_PROFILES = 2*1024*1024


class BundledMeasurementError(Exception):
    """Fixed refusal without source/native/profile/report bytes or paths."""


def _session(toolchain, snapshot, cases, *, inputs, docker):
    staged = []

    def stage(root, run):
        payloads, tools = llvm._stage(root, run, snapshot, inputs=inputs)
        staged.append(copy.deepcopy(tools))
        return payloads, tools

    result = compiler._compiler_session(toolchain, stage, cases, docker=docker)
    if (type(result) is not dict or set(result) != {"image", "tools", "cases", "invocations"}
            or len(staged) != 1 or not staged[0] or result["tools"] != staged[0] or set(result["cases"]) != set(cases)
            or result["invocations"] != {case: list(compiler._profile_argv(case)) for case in cases}):
        raise BundledMeasurementError("bundled LLVM staged runtime context differs")
    for case in cases:
        row = result["cases"][case]
        values = (row["returncode"], *(_stream(row["streams"][name], compiler.MAX_CAPTURE) for name in ("stdout", "stderr", "artifact")))
        if type(values[0]) is not int or compiler._case(case, values) != row:
            raise BundledMeasurementError("bundled LLVM status or stream context differs")
    return result


def _profiles(captured, source, tools):
    reference = captured["production"]
    original = capture._reference(reference, source)
    built = captured["build"]
    driver = capture._instrumented(built, source)
    if (captured["schema"] != "ver35-bundled-statement-coverage-probe-v1" or captured["source_bundle"] != source.describe()
            or captured["driver"] != _identity(driver) or original == driver
            or any(built[key] != reference["build"][key] for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input"))
            or set(captured["runtime"]) != set(capture.production.FIXTURES)
            or captured["fixtures"] != {name: _identity(raw) for name, raw in capture.production.FIXTURES.items()}
            or captured["scripts"] != {"statement-categories-"+name: compiler._script("statement-categories-"+name, capture=capture.MODE) for name in capture.production.FIXTURES}
            or captured["intrinsic_feature_context"] != "fixed-bootstrap-core-intrinsics-fixture-only"
            or any(identity != built["tools"].get(name) for name, identity in tools.items())):
        raise BundledMeasurementError("bundled measurement owned build context differs")
    profiles, total = {}, 0
    for name in capture.production.FIXTURES:
        case = "statement-categories-"+name
        run = captured["runtime"][name]
        capture._case(run, case)
        if run["tools"] != tools or any(run[key] != reference["runtime"][name][key] for key in ("tools", "cases", "invocations")):
            raise BundledMeasurementError("bundled measurement ordinary peer context differs")
        raw = _stream(run["coverage_profiles"][case]["raw_profile"], 512*1024)
        total += len(raw)
        if total > MAX_PROFILES:
            raise BundledMeasurementError("bundled measurement aggregate profile budget differs")
        profiles["input/profiles/"+case+".profraw"] = raw
    return driver, profiles


def probe_bundled_native_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        snapshot = snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, LLVMToolsError, OSError, ValueError, TypeError):
        raise BundledMeasurementError("bundled measurement source or LLVM input admission refused") from None
    try:
        versioned = _session(toolchain, snapshot, llvm.CASES, inputs={}, docker=docker)
        captured = capture.probe_statement_coverage(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                   source_bundle_sha256=source_bundle_sha256, docker=docker)
        tools = versioned["tools"]
        driver, profiles = _profiles(captured, source, tools)
        library = next(asset.payload for asset in snapshot.assets if asset.role == "llvm-library")
        if captured["build"]["tools"].get("/"+llvm.LIBRARY) != _identity(library):
            raise BundledMeasurementError("bundled measurement compiler LLVM role differs")
        # valid.profraw is solely the unchanged mixed-negative control's alias.
        # The positive command lists only the ten explicit statement paths.
        inputs = profiles | {"input/profiles/valid.profraw": profiles["input/profiles/statement-categories-valid.profraw"],
                             "input/profiles/malformed.profraw": b"\0"}
        merged = _session(toolchain, snapshot, MERGE_CASES, inputs=inputs, docker=docker)
        if merged["tools"] != tools:
            raise BundledMeasurementError("bundled measurement merge tool context differs")
        profile = _stream(merged["cases"][MERGE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        members = {row.name: row.payload for row in source.bundle.members}
        export_inputs = {"input/merged.profdata": profile, "input/bundled-definition-driver.coverage": driver,
                         "input/producer-src/manifest.json": source.bundle.canonical} | {"input/producer-src/"+name: raw for name, raw in members.items()}
        exported = {}
        for case in EXPORTS:
            run = _session(toolchain, snapshot, (case,), inputs=export_inputs, docker=docker)
            if run["tools"] != tools:
                raise BundledMeasurementError("bundled measurement export tool context differs")
            exported[case] = run
        summary_raw = _stream(exported[EXPORTS[0]]["cases"][EXPORTS[0]]["streams"]["stdout"], data.MAX_SUMMARY)
        lines_raw = _stream(exported[EXPORTS[1]]["cases"][EXPORTS[1]]["streams"]["stdout"], data.MAX_DETAIL)
        arguments = {"manifest": source.bundle.canonical, "source_members": members, "expected_sha256": source_bundle_sha256}
        summary = data.decode_bundled_summary(summary_raw, **arguments)
        lines = data.decode_bundled_lines(lines_raw, **arguments)
        if lines.summary != summary_raw:
            raise BundledMeasurementError("bundled measurement normalized summary correspondence differs")
    except (compiler.CompilerError, capture.StatementCoverageError, capture.production.StatementProbeError, capture.production.NativeError,
            capture.production.CaptureError, data.BundledCoverageError, KeyError, ValueError, TypeError):
        raise BundledMeasurementError("isolated bundled measurement processing refused") from None
    return {"schema": "ver35-bundled-native-coverage-probe-v1", "source_bundle": source.describe(), "llvm_inputs": snapshot.describe(),
            "versions": versioned, "fixtures": captured, "merge": merged, "exports": exported, "coverage": summary.describe(), "lines": lines.describe(),
            "summary_correspondence": "exact-normalized-bytes", "measurement_status": "measured-instrumented-fixed-statement-fixtures",
            "scope": "two-source-producer-statement-fixtures-only", "other_producer_modes": "not-measured",
            "mapping_completeness": "not-established", "summary_reconciliation": "not-established", "measurement_origin": "local-tools-not-authenticated",
            "production_artifact_coverage": "not-established", "sdk_compiler_library_coverage": "not-measured", "branch_coverage": "not-measured",
            "region_coverage": "not-measured", "semantic_completeness": "not-established", "effect_closure": "not-established",
            "source_native_binding": "local-owned-context-only", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
