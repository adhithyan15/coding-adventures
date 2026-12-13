"""Own thirty-one frames; JSON/LCOV agreement is still common-producer data.

Every export receives the same locally retained driver/profile/source map.
Reusing an opaque returned merged profile would not prove which bytes an
earlier export consumed. Instead this application directly owns the original
processing sequence through its existing narrow helpers. VER35dw.
"""

from __future__ import annotations

import ver35_bundled_native_coverage as base
import ver35_json_lcov_lines as json_data

compiler, builder, sources, data = base.compiler, base.builder, base.sources, base.data
_identity, _stream = base._identity, base._stream
CASE = compiler.BUNDLED_LLVM_JSON_EXPORT
EXPORTS = (*base.EXPORTS, CASE)


class BundledJSONError(Exception):
    """Fixed refusal without native/profile/report/source/tool/path values."""


def probe_bundled_json_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        snapshot = base.snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, base.LLVMToolsError, OSError, ValueError, TypeError):
        raise BundledJSONError("bundled JSON source or LLVM input admission refused") from None
    try:
        versioned = base._session(toolchain, snapshot, base.llvm.CASES, inputs={}, docker=docker)
        captured = base.capture.probe_statement_coverage(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                       source_bundle_sha256=source_bundle_sha256, docker=docker)
        tools = versioned["tools"]
        driver, profiles = base._profiles(captured, source, tools)
        library = next(asset.payload for asset in snapshot.assets if asset.role == "llvm-library")
        if captured["build"]["tools"].get("/"+base.llvm.LIBRARY) != _identity(library):
            raise BundledJSONError("bundled JSON compiler LLVM role differs")
        inputs = profiles | {"input/profiles/valid.profraw": profiles["input/profiles/statement-categories-valid.profraw"],
                             "input/profiles/malformed.profraw": b"\0"}
        merged = base._session(toolchain, snapshot, base.MERGE_CASES, inputs=inputs, docker=docker)
        if merged["tools"] != tools:
            raise BundledJSONError("bundled JSON merge tool context differs")
        profile = _stream(merged["cases"][base.MERGE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        members = {row.name: row.payload for row in source.bundle.members}
        retained = {"input/merged.profdata": profile, "input/bundled-definition-driver.coverage": driver,
                    "input/producer-src/manifest.json": source.bundle.canonical} | {"input/producer-src/"+name: raw for name, raw in members.items()}
        exported = {}
        for case in EXPORTS:
            run = base._session(toolchain, snapshot, (case,), inputs=retained, docker=docker)
            if run["tools"] != tools:
                raise BundledJSONError("bundled JSON export tool context differs")
            exported[case] = run
        summary_raw = _stream(exported[base.EXPORTS[0]]["cases"][base.EXPORTS[0]]["streams"]["stdout"], data.MAX_SUMMARY)
        lines_raw = _stream(exported[base.EXPORTS[1]]["cases"][base.EXPORTS[1]]["streams"]["stdout"], data.MAX_DETAIL)
        json_raw = _stream(exported[CASE]["cases"][CASE]["streams"]["stdout"], json_data.MAX_BYTES)
        arguments = {"manifest": source.bundle.canonical, "source_members": members, "expected_sha256": source_bundle_sha256}
        summary = data.decode_bundled_summary(summary_raw, **arguments)
        lines = data.decode_bundled_lines(lines_raw, **arguments)
        if lines.summary != summary_raw:
            raise BundledJSONError("bundled JSON normalized summary correspondence differs")
        combined = json_data.decode_json_lcov_lines(json_raw, lines_raw, **arguments)
    except (compiler.CompilerError, base.BundledMeasurementError, base.capture.StatementCoverageError,
            base.capture.production.StatementProbeError, base.capture.production.NativeError, base.capture.production.CaptureError,
            data.BundledCoverageError, json_data.JSONLCOVError, KeyError, ValueError, TypeError):
        raise BundledJSONError("isolated bundled JSON processing refused") from None
    return {"schema": "ver35-bundled-json-coverage-probe-v1", "source_bundle": source.describe(), "llvm_inputs": snapshot.describe(),
            "versions": versioned, "fixtures": captured, "merge": merged, "exports": exported,
            "coverage": summary.describe(), "lines": lines.describe(), "json_lines": combined.describe(),
            "summary_correspondence": "exact-normalized-bytes", "file_line_correspondence": "exact-ordered-data-only",
            "measurement_status": "measured-instrumented-fixed-statement-fixtures-json-data",
            "scope": "two-source-producer-ten-statement-fixtures-only", "other_producer_modes": "not-measured",
            "mapping_completeness": "not-established", "measurement_origin": "local-tools-not-authenticated",
            "summary_reconciliation": "not-established", "source_native_binding": "local-owned-context-only",
            "production_artifact_coverage": "not-established", "sdk_compiler_library_coverage": "not-measured",
            "branch_coverage": "not-measured", "region_coverage": "not-measured", "semantic_completeness": "not-established",
            "effect_closure": "not-established", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
