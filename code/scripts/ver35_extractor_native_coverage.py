"""Measure fifty-one explicit profiles after four original native handoffs.

All older scopes stay separate. Original source and both native roles must
agree across fresh owners; finite packets never upgrade error strength,
source/effect completeness, authenticated origin or release authority. VER35dp.
"""

from __future__ import annotations

import ver35_bundled_extractor_coverage as extractor
import ver35_resolver_native_coverage as prior

base, statements, loader, resolver = prior.base, prior.statements, prior.loader, prior.resolver
builder, sources, compiler, data = prior.builder, prior.sources, prior.compiler, prior.data
_identity, _stream = prior._identity, prior._stream
MERGE = compiler.BUNDLED_LLVM_EXTRACTOR_MERGE
MERGE_CASES = (MERGE, "llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed")


class ExtractorMeasurementError(Exception):
    """Fixed refusal without source/native/profile/diagnostic bytes or paths."""


def _profiles(captured, loaded, resolved, extracted, source, tools):
    retained, profiles = prior._profiles(captured, loaded, resolved, source, tools)
    original = extractor._reference(extracted["production"], source)
    driver = extractor.capture._instrumented(extracted["build"], source)
    statement_build, production = captured["original"]["build"], captured["original"]["production"]["build"]
    fixtures = extractor.production._fixtures()
    if (original != extractor.native._native(production, source) or driver != retained
            or extracted["schema"] != "ver35-bundled-extractor-coverage-probe-v1" or extracted["source_bundle"] != source.describe()
            or extracted["driver"] != _identity(driver) or extracted["native_binary_alias"] != extractor.ALIAS
            or tuple(extracted["runtime"]) != tuple(fixtures)
            or extracted["fixtures"] != {case: {path: _identity(raw) for path, raw in files.items()} for case, files in fixtures.items()}
            or extracted["scripts"] != {case: compiler._script(case, capture=extractor.MODE) for case in fixtures}
            or extracted["legacy_error_premise"] != "rendered-text-only"
            or extracted["structured_error_premise"] != "fixed-source-direct-primary-data"
            or any(extracted["build"][key] != statement_build[key] or extracted["production"]["build"][key] != production[key]
                   for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input"))):
        raise ExtractorMeasurementError("expanded extractor original native or build roles differ")
    total = sum(map(len, profiles.values()))
    for case in fixtures:
        run, expected = extracted["runtime"][case], extracted["production"]["runtime"][case]
        extractor.capture._admit_case(run, case, schema=extractor.SCHEMA, mode=extractor.MODE)
        if run["tools"] != tools or any(run[key] != expected[key] for key in ("tools", "cases", "invocations")):
            raise ExtractorMeasurementError("expanded extractor finite peer or tool context differs")
        raw = _stream(run["coverage_profiles"][case]["raw_profile"], 512*1024)
        total += len(raw)
        if total > base.MAX_PROFILES:
            raise ExtractorMeasurementError("expanded extractor aggregate profile budget differs")
        profiles["input/profiles/"+case+".profraw"] = raw
    return driver, profiles


def probe_extractor_native_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        snapshot = base.snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, base.LLVMToolsError, OSError, ValueError, TypeError):
        raise ExtractorMeasurementError("expanded extractor source or LLVM input admission refused") from None
    try:
        versioned = base._session(toolchain, snapshot, base.llvm.CASES, inputs={}, docker=docker)
        arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                     "source_bundle_sha256": source_bundle_sha256, "docker": docker}
        captured = statements.probe_statement_extra_coverage(**arguments)
        loaded = loader.probe_bundled_loader_coverage(**arguments)
        resolved = resolver.probe_bundled_resolver_coverage(**arguments)
        extracted = extractor.probe_bundled_extractor_coverage(**arguments)
        tools = versioned["tools"]
        driver, profiles = _profiles(captured, loaded, resolved, extracted, source, tools)
        inputs = profiles | {"input/profiles/valid.profraw": profiles["input/profiles/statement-categories-valid.profraw"],
                             "input/profiles/malformed.profraw": b"\0"}
        merged = base._session(toolchain, snapshot, MERGE_CASES, inputs=inputs, docker=docker)
        if merged["tools"] != tools:
            raise ExtractorMeasurementError("expanded extractor merge tools differ")
        profile = _stream(merged["cases"][MERGE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        members = {row.name: row.payload for row in source.bundle.members}
        export_inputs = {"input/merged.profdata": profile, "input/bundled-definition-driver.coverage": driver,
                         "input/producer-src/manifest.json": source.bundle.canonical} | {"input/producer-src/"+name: raw for name, raw in members.items()}
        exported = {}
        for case in base.EXPORTS:
            run = base._session(toolchain, snapshot, (case,), inputs=export_inputs, docker=docker)
            if run["tools"] != tools:
                raise ExtractorMeasurementError("expanded extractor export tools differ")
            exported[case] = run
        summary_raw = _stream(exported[base.EXPORTS[0]]["cases"][base.EXPORTS[0]]["streams"]["stdout"], data.MAX_SUMMARY)
        lines_raw = _stream(exported[base.EXPORTS[1]]["cases"][base.EXPORTS[1]]["streams"]["stdout"], data.MAX_DETAIL)
        arguments = {"manifest": source.bundle.canonical, "source_members": members, "expected_sha256": source_bundle_sha256}
        summary = data.decode_bundled_summary(summary_raw, **arguments)
        lines = data.decode_bundled_lines(lines_raw, **arguments)
        if lines.summary != summary_raw:
            raise ExtractorMeasurementError("expanded extractor normalized summary correspondence differs")
    except (prior.ResolverMeasurementError, base.BundledMeasurementError, prior.prior.StatementLoaderMeasurementError, prior.prior.prior.ExtraMeasurementError,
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
            compiler.CompilerError, compiler.outer.ProbeError, data.BundledCoverageError, KeyError, ValueError, TypeError):
        raise ExtractorMeasurementError("isolated expanded extractor measurement processing refused") from None
    return {"schema": "ver35-extractor-native-coverage-probe-v1", "source_bundle": source.describe(), "llvm_inputs": snapshot.describe(),
            "versions": versioned, "statements": captured, "loaders": loaded, "resolvers": resolved, "extractors": extracted, "merge": merged, "exports": exported,
            "coverage": summary.describe(), "lines": lines.describe(), "summary_correspondence": "exact-normalized-bytes",
            "measurement_status": "measured-instrumented-thirteen-statement-seven-loader-twelve-resolver-nineteen-extractor-fixtures",
            "scope": "two-source-producer-thirteen-statement-seven-loader-twelve-resolver-nineteen-extractor-fixtures-only", "other_producer_modes": "not-measured",
            "mapping_completeness": "not-established", "summary_reconciliation": "not-established", "measurement_origin": "local-tools-not-authenticated",
            "production_artifact_coverage": "not-established", "sdk_compiler_library_coverage": "not-measured", "branch_coverage": "not-measured",
            "region_coverage": "not-measured", "semantic_completeness": "not-established", "effect_closure": "not-established",
            "source_native_binding": "local-owned-context-only", "physical_read_observation": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
