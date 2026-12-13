"""Measure thirteen owned peers while preserving the earlier ten-peer scope.

All native formats stay inside the existing offline LLVM roots. Independent
export decoding and exact normalized correspondence preserve distinct line
units; no mapping/SDK/production/effect/origin/eligibility claim follows.
VER35de.
"""

from __future__ import annotations

import ver35_bundled_native_coverage as base
import ver35_statement_extra_coverage as capture

extra, original, builder = capture.extra, capture.capture, capture.builder
sources, compiler, data = capture.sources, capture.compiler, base.data
_identity, _stream = base._identity, base._stream
MERGE = compiler.BUNDLED_LLVM_EXTRA_MERGE
MERGE_CASES = (MERGE, "llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed")


class ExtraMeasurementError(Exception):
    """Fixed refusal without native/source/profile/report bytes or paths."""


def _profiles(captured, source, tools):
    retained, profiles = base._profiles(captured["original"], source, tools)
    production, driver = capture._owned(captured["original"], source)
    positive = captured["extra_production"]
    if (driver != retained or captured["schema"] != "ver35-extra-statement-coverage-probe-v1"
            or captured["source_bundle"] != source.describe() or captured["driver"] != _identity(driver)
            or set(captured["runtime"]) != set(extra.FIXTURES)
            or captured["sources"] != {name: _identity(raw) for name, raw in extra.FIXTURES.items()}
            or captured["scripts"] != {"statement-extra-"+name: compiler._script("statement-extra-"+name, capture=capture.MODE) for name in extra.FIXTURES}
            or captured["intrinsic_feature_context"] != "original-copy-and-separate-assume-fixtures-only"
            or positive["schema"] != "ver35-extra-statement-probe-v1" or positive["source_bundle"] != source.describe()
            or positive["driver"] != _identity(production) or positive["production"] != captured["original"]["production"]
            or positive["sources"] != captured["sources"] or set(positive["runtime"]) != set(extra.FIXTURES)
            or set(positive["observations"]) != set(extra.FIXTURES)
            or positive["scripts"] != {"statement-extra-"+name: compiler._script("statement-extra-"+name) for name in extra.FIXTURES}
            or positive["intrinsic_feature_context"] != captured["intrinsic_feature_context"]):
        raise ExtraMeasurementError("extra measurement owned source or fixture roles differ")
    total = sum(map(len, profiles.values()))
    for name in extra.FIXTURES:
        case = "statement-extra-"+name
        expected = positive["runtime"][name]
        values = extra.production._case(expected, case)
        value = extra.production.statements.decode_statements(values[3])
        policy = extra._witness(value, name)
        observation = {"statements": value.describe(), "import_policy": policy.describe(), "sdk_body_effects": "not-projected"}
        if observation != positive["observations"][name]:
            raise ExtraMeasurementError("extra measurement own-policy observation differs")
        run = captured["runtime"][name]
        original._admit_case(run, case, schema=capture.SCHEMA, mode=capture.MODE)
        if run["tools"] != tools or any(run[key] != expected[key] for key in ("tools", "cases", "invocations")):
            raise ExtraMeasurementError("extra measurement finite peer or tool context differs")
        raw = _stream(run["coverage_profiles"][case]["raw_profile"], 512*1024)
        total += len(raw)
        if total > base.MAX_PROFILES:
            raise ExtraMeasurementError("extra measurement aggregate profile budget differs")
        profiles["input/profiles/"+case+".profraw"] = raw
    return driver, profiles


def probe_statement_extra_native_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        snapshot = base.snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, base.LLVMToolsError, OSError, ValueError, TypeError):
        raise ExtraMeasurementError("extra measurement source or LLVM input admission refused") from None
    try:
        versioned = base._session(toolchain, snapshot, base.llvm.CASES, inputs={}, docker=docker)
        captured = capture.probe_statement_extra_coverage(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                         source_bundle_sha256=source_bundle_sha256, docker=docker)
        tools = versioned["tools"]
        driver, profiles = _profiles(captured, source, tools)
        inputs = profiles | {"input/profiles/valid.profraw": profiles["input/profiles/statement-categories-valid.profraw"],
                             "input/profiles/malformed.profraw": b"\0"}
        merged = base._session(toolchain, snapshot, MERGE_CASES, inputs=inputs, docker=docker)
        if merged["tools"] != tools:
            raise ExtraMeasurementError("extra measurement merge tools differ")
        profile = _stream(merged["cases"][MERGE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        members = {row.name: row.payload for row in source.bundle.members}
        export_inputs = {"input/merged.profdata": profile, "input/bundled-definition-driver.coverage": driver,
                         "input/producer-src/manifest.json": source.bundle.canonical} | {"input/producer-src/"+name: raw for name, raw in members.items()}
        exported = {}
        for case in base.EXPORTS:
            run = base._session(toolchain, snapshot, (case,), inputs=export_inputs, docker=docker)
            if run["tools"] != tools:
                raise ExtraMeasurementError("extra measurement export tools differ")
            exported[case] = run
        summary_raw = _stream(exported[base.EXPORTS[0]]["cases"][base.EXPORTS[0]]["streams"]["stdout"], data.MAX_SUMMARY)
        lines_raw = _stream(exported[base.EXPORTS[1]]["cases"][base.EXPORTS[1]]["streams"]["stdout"], data.MAX_DETAIL)
        arguments = {"manifest": source.bundle.canonical, "source_members": members, "expected_sha256": source_bundle_sha256}
        summary = data.decode_bundled_summary(summary_raw, **arguments)
        lines = data.decode_bundled_lines(lines_raw, **arguments)
        if lines.summary != summary_raw:
            raise ExtraMeasurementError("extra measurement normalized summary correspondence differs")
    except (base.BundledMeasurementError, capture.ExtraCoverageError, original.StatementCoverageError, extra.StatementExtraError,
            extra.production.StatementProbeError, extra.production.prior.ContextProbeError, extra.ImportPolicyError, extra.production.NativeError,
            extra.production.CaptureError, extra.production.statements.StatementError, compiler.CompilerError, data.BundledCoverageError, KeyError, ValueError, TypeError):
        raise ExtraMeasurementError("isolated extra measurement processing refused") from None
    return {"schema": "ver35-extra-statement-native-coverage-probe-v1", "source_bundle": source.describe(), "llvm_inputs": snapshot.describe(),
            "versions": versioned, "fixtures": captured, "merge": merged, "exports": exported, "coverage": summary.describe(), "lines": lines.describe(),
            "summary_correspondence": "exact-normalized-bytes", "measurement_status": "measured-instrumented-thirteen-statement-fixtures",
            "scope": "two-source-producer-thirteen-statement-fixtures-only", "other_producer_modes": "not-measured",
            "mapping_completeness": "not-established", "summary_reconciliation": "not-established", "measurement_origin": "local-tools-not-authenticated",
            "production_artifact_coverage": "not-established", "sdk_compiler_library_coverage": "not-measured", "branch_coverage": "not-measured",
            "region_coverage": "not-measured", "semantic_completeness": "not-established", "effect_closure": "not-established",
            "source_native_binding": "local-owned-context-only", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
