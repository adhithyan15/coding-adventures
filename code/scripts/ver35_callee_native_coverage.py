"""Sixty-two named fixture profiles retain five original native handoffs.

The shared MIR reference is checked as whole finite packet data and measured
once. Earlier scopes remain separate. No ordinal-ID/policy transfer, mapping
completeness, authenticated origin or capability verdict follows. VER35ds.
"""

from __future__ import annotations

import ver35_bundled_callee_coverage as callee
import ver35_extractor_native_coverage as expanded

extractor, prior = expanded.extractor, expanded.prior
base, statements, loader, resolver = prior.base, prior.statements, prior.loader, prior.resolver
builder, sources, compiler, data = prior.builder, prior.sources, prior.compiler, prior.data
_identity, _stream = prior._identity, prior._stream
MERGE = compiler.BUNDLED_LLVM_CALLEE_MERGE
MERGE_CASES = (MERGE, "llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed")


class CalleeMeasurementError(Exception):
    """Fixed refusal without source/native/profile/diagnostic bytes or paths."""


def _profiles(captured, loaded, resolved, extracted, called, source, tools):
    retained, profiles = expanded._profiles(captured, loaded, resolved, extracted, source, tools)
    original = callee._reference(called["production"], source)
    driver = callee.capture._instrumented(called["build"], source)
    statement_build, production = captured["original"]["build"], captured["original"]["production"]["build"]
    fixtures = {case: files for case, files in callee.production._fixtures().items() if case != "typed-mir-valid"}
    if (original != callee.native._native(production, source) or driver != retained
            or called["schema"] != "ver35-bundled-callee-coverage-probe-v1" or called["source_bundle"] != source.describe()
            or called["driver"] != _identity(driver) or called["native_binary_alias"] != callee.ALIAS
            or tuple(called["runtime"]) != tuple(fixtures)
            or called["fixtures"] != {case: {path: _identity(raw) for path, raw in files.items()} for case, files in fixtures.items()}
            or called["scripts"] != {case: compiler._script(case, capture=callee.MODE) for case in fixtures}
            or called["production_reference_role"] != "typed-mir-valid-production-only"
            or called["import_policy_scope"] != "own-production-four-combined-contexts-only"
            or any(called["build"][key] != statement_build[key] or called["production"]["build"][key] != production[key]
                   for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input"))):
        raise CalleeMeasurementError("expanded callee original native or build roles differ")
    if any(called["production"]["runtime"]["typed-mir-valid"][key] != extracted["production"]["runtime"]["typed-mir-valid"][key]
           for key in ("tools", "cases", "invocations")):
        raise CalleeMeasurementError("expanded callee original MIR reference packet differs")
    total = sum(map(len, profiles.values()))
    for case in fixtures:
        run, expected = called["runtime"][case], called["production"]["runtime"][case]
        callee.capture._admit_case(run, case, schema=callee.SCHEMA, mode=callee.MODE)
        if run["tools"] != tools or any(run[key] != expected[key] for key in ("tools", "cases", "invocations")):
            raise CalleeMeasurementError("expanded callee finite peer or tool context differs")
        raw = _stream(run["coverage_profiles"][case]["raw_profile"], 512*1024)
        total += len(raw)
        if total > base.MAX_PROFILES:
            raise CalleeMeasurementError("expanded callee aggregate profile budget differs")
        profiles["input/profiles/"+case+".profraw"] = raw
    return driver, profiles


def probe_callee_native_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        snapshot = base.snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, base.LLVMToolsError, OSError, ValueError, TypeError):
        raise CalleeMeasurementError("expanded callee source or LLVM input admission refused") from None
    try:
        versioned = base._session(toolchain, snapshot, base.llvm.CASES, inputs={}, docker=docker)
        arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                     "source_bundle_sha256": source_bundle_sha256, "docker": docker}
        captured = statements.probe_statement_extra_coverage(**arguments)
        loaded = loader.probe_bundled_loader_coverage(**arguments)
        resolved = resolver.probe_bundled_resolver_coverage(**arguments)
        extracted = extractor.probe_bundled_extractor_coverage(**arguments)
        called = callee.probe_bundled_callee_coverage(**arguments)
        tools = versioned["tools"]
        driver, profiles = _profiles(captured, loaded, resolved, extracted, called, source, tools)
        inputs = profiles | {"input/profiles/valid.profraw": profiles["input/profiles/statement-categories-valid.profraw"],
                             "input/profiles/malformed.profraw": b"\0"}
        merged = base._session(toolchain, snapshot, MERGE_CASES, inputs=inputs, docker=docker)
        if merged["tools"] != tools:
            raise CalleeMeasurementError("expanded callee merge tools differ")
        profile = _stream(merged["cases"][MERGE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        members = {row.name: row.payload for row in source.bundle.members}
        export_inputs = {"input/merged.profdata": profile, "input/bundled-definition-driver.coverage": driver,
                         "input/producer-src/manifest.json": source.bundle.canonical} | {"input/producer-src/"+name: raw for name, raw in members.items()}
        exported = {}
        for case in base.EXPORTS:
            run = base._session(toolchain, snapshot, (case,), inputs=export_inputs, docker=docker)
            if run["tools"] != tools:
                raise CalleeMeasurementError("expanded callee export tools differ")
            exported[case] = run
        summary_raw = _stream(exported[base.EXPORTS[0]]["cases"][base.EXPORTS[0]]["streams"]["stdout"], data.MAX_SUMMARY)
        lines_raw = _stream(exported[base.EXPORTS[1]]["cases"][base.EXPORTS[1]]["streams"]["stdout"], data.MAX_DETAIL)
        arguments = {"manifest": source.bundle.canonical, "source_members": members, "expected_sha256": source_bundle_sha256}
        summary = data.decode_bundled_summary(summary_raw, **arguments)
        lines = data.decode_bundled_lines(lines_raw, **arguments)
        if lines.summary != summary_raw:
            raise CalleeMeasurementError("expanded callee normalized summary correspondence differs")
    except (expanded.ExtractorMeasurementError, prior.ResolverMeasurementError, base.BundledMeasurementError,
            prior.prior.StatementLoaderMeasurementError, prior.prior.prior.ExtraMeasurementError,
            statements.ExtraCoverageError, loader.BundledLoaderCoverageError, loader.production.BundledLoaderError,
            resolver.BundledResolverCoverageError, resolver.production.BundledResolverError,
            resolver.native.StatementProbeError, resolver.native.NativeError, resolver.native.CaptureError, resolver.capture.StatementCoverageError,
            resolver.uses.UseProbeError, resolver.uses.uses.UseProjectionError, resolver.modules.ModuleProbeError, resolver.modules.modules.ModuleProjectionError,
            loader.production.loader.LoaderJournalError, statements.extra.StatementExtraError, statements.extra.production.prior.ContextProbeError,
            statements.extra.ImportPolicyError, statements.extra.production.statements.StatementError,
            extractor.BundledExtractorCoverageError, extractor.production.BundledExtractorError,
            extractor.production.definitions.InventoryError, extractor.production.definitions.DefinitionProbeError,
            extractor.production.mir.ProjectionError, extractor.production.mir.MirDriverError, extractor.production.source_map.SourceMapError,
            extractor.production.externs.ExternError, extractor.production.externs.ExternProbeError,
            extractor.structured.mir_refusal.MirRefusalError, extractor.structured.refusal.FixtureRefusalError,
            callee.BundledCalleeCoverageError, callee.production.BundledCalleeError, callee.production.callees.callees.CalleeError,
            callee.production.callees.refusal.CalleeRefusalError, callee.production.contexts.ContextProbeError,
            callee.production.contexts.context.CalleeContextError, callee.production.contexts.refusal.ContextRefusalError,
            compiler.CompilerError, compiler.outer.ProbeError, data.BundledCoverageError, KeyError, ValueError, TypeError):
        raise CalleeMeasurementError("isolated expanded callee measurement processing refused") from None
    return {"schema": "ver35-callee-native-coverage-probe-v1", "source_bundle": source.describe(), "llvm_inputs": snapshot.describe(),
            "versions": versioned, "statements": captured, "loaders": loaded, "resolvers": resolved, "extractors": extracted, "callees": called,
            "merge": merged, "exports": exported, "coverage": summary.describe(), "lines": lines.describe(), "summary_correspondence": "exact-normalized-bytes",
            "measurement_status": "measured-instrumented-thirteen-statement-seven-loader-twelve-resolver-nineteen-extractor-eleven-callee-fixtures",
            "scope": "two-source-producer-thirteen-statement-seven-loader-twelve-resolver-nineteen-extractor-eleven-callee-fixtures-only",
            "other_producer_modes": "not-measured", "mapping_completeness": "not-established", "summary_reconciliation": "not-established",
            "measurement_origin": "local-tools-not-authenticated", "production_artifact_coverage": "not-established",
            "sdk_compiler_library_coverage": "not-measured", "branch_coverage": "not-measured", "region_coverage": "not-measured",
            "semantic_completeness": "not-established", "effect_closure": "not-established", "source_native_binding": "local-owned-context-only",
            "physical_read_observation": "not-established", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
