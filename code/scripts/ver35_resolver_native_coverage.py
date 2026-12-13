"""Measure thirty-two explicit profile roles after three owned native matches.

All older scopes remain separate. Equal original native bytes and contexts
are checked, never inferred from compiler IDs or fixture names. Native parsing
stays in existing isolated LLVM roots; no mapping/effect/origin verdict follows.
VER35dm.
"""

from __future__ import annotations

import ver35_bundled_resolver_coverage as resolver
import ver35_statement_loader_native_coverage as prior

base, statements, loader = prior.base, prior.statements, prior.loader
builder, sources, compiler, data = prior.builder, prior.sources, prior.compiler, prior.data
_identity, _stream = prior._identity, prior._stream
MERGE = compiler.BUNDLED_LLVM_RESOLVER_MERGE
MERGE_CASES = (MERGE, "llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed")


class ResolverMeasurementError(Exception):
    """Fixed refusal without native/profile/source/report bytes or paths."""


def _profiles(captured, loaded, resolved, source, tools):
    retained, profiles = prior._profiles(captured, loaded, source, tools)
    original = resolver._reference(resolved["production"], source)
    driver = resolver.capture._instrumented(resolved["build"], source)
    statement_build = captured["original"]["build"]
    production = captured["original"]["production"]["build"]
    if (original != resolver.native._native(production, source) or driver != retained
            or resolved["schema"] != "ver35-bundled-resolver-coverage-probe-v1" or resolved["source_bundle"] != source.describe()
            or resolved["driver"] != _identity(driver) or resolved["native_binary_alias"] != resolver.ALIAS
            or set(resolved["runtime"]) != set(resolver.production.FIXTURES)
            or resolved["fixtures"] != {family: {name: _identity(raw) for name, raw in fixtures.items()} for family, fixtures in resolver.production.FIXTURES.items()}
            or resolved["scripts"] != {family: {name: compiler._script(family+"-"+name, capture=resolver.MODE) for name in fixtures} for family, fixtures in resolver.production.FIXTURES.items()}
            or any(resolved["build"][key] != statement_build[key] or resolved["production"]["build"][key] != production[key]
                   for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input"))):
        raise ResolverMeasurementError("expanded resolver original native or build roles differ")
    total = sum(map(len, profiles.values()))
    for family, fixtures in resolver.production.FIXTURES.items():
        if set(resolved["runtime"][family]) != set(fixtures):
            raise ResolverMeasurementError("expanded resolver original fixture families differ")
        for name in fixtures:
            case = family+"-"+name
            run, expected = resolved["runtime"][family][name], resolved["production"]["runtime"][family][name]
            resolver.capture._admit_case(run, case, schema=resolver.SCHEMA, mode=resolver.MODE)
            if run["tools"] != tools or any(run[key] != expected[key] for key in ("tools", "cases", "invocations")):
                raise ResolverMeasurementError("expanded resolver finite peer or tool context differs")
            raw = _stream(run["coverage_profiles"][case]["raw_profile"], 512*1024)
            total += len(raw)
            if total > base.MAX_PROFILES:
                raise ResolverMeasurementError("expanded resolver aggregate profile budget differs")
            profiles["input/profiles/"+case+".profraw"] = raw
    return driver, profiles


def probe_resolver_native_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        snapshot = base.snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, base.LLVMToolsError, OSError, ValueError, TypeError):
        raise ResolverMeasurementError("expanded resolver source or LLVM input admission refused") from None
    try:
        versioned = base._session(toolchain, snapshot, base.llvm.CASES, inputs={}, docker=docker)
        arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                     "source_bundle_sha256": source_bundle_sha256, "docker": docker}
        captured = statements.probe_statement_extra_coverage(**arguments)
        loaded = loader.probe_bundled_loader_coverage(**arguments)
        resolved = resolver.probe_bundled_resolver_coverage(**arguments)
        tools = versioned["tools"]
        driver, profiles = _profiles(captured, loaded, resolved, source, tools)
        inputs = profiles | {"input/profiles/valid.profraw": profiles["input/profiles/statement-categories-valid.profraw"],
                             "input/profiles/malformed.profraw": b"\0"}
        merged = base._session(toolchain, snapshot, MERGE_CASES, inputs=inputs, docker=docker)
        if merged["tools"] != tools:
            raise ResolverMeasurementError("expanded resolver merge tools differ")
        profile = _stream(merged["cases"][MERGE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        members = {row.name: row.payload for row in source.bundle.members}
        export_inputs = {"input/merged.profdata": profile, "input/bundled-definition-driver.coverage": driver,
                         "input/producer-src/manifest.json": source.bundle.canonical} | {"input/producer-src/"+name: raw for name, raw in members.items()}
        exported = {}
        for case in base.EXPORTS:
            run = base._session(toolchain, snapshot, (case,), inputs=export_inputs, docker=docker)
            if run["tools"] != tools:
                raise ResolverMeasurementError("expanded resolver export tools differ")
            exported[case] = run
        summary_raw = _stream(exported[base.EXPORTS[0]]["cases"][base.EXPORTS[0]]["streams"]["stdout"], data.MAX_SUMMARY)
        lines_raw = _stream(exported[base.EXPORTS[1]]["cases"][base.EXPORTS[1]]["streams"]["stdout"], data.MAX_DETAIL)
        arguments = {"manifest": source.bundle.canonical, "source_members": members, "expected_sha256": source_bundle_sha256}
        summary = data.decode_bundled_summary(summary_raw, **arguments)
        lines = data.decode_bundled_lines(lines_raw, **arguments)
        if lines.summary != summary_raw:
            raise ResolverMeasurementError("expanded resolver normalized summary correspondence differs")
    except (base.BundledMeasurementError, prior.StatementLoaderMeasurementError, prior.prior.ExtraMeasurementError,
            statements.ExtraCoverageError, loader.BundledLoaderCoverageError, loader.production.BundledLoaderError,
            resolver.BundledResolverCoverageError, resolver.production.BundledResolverError,
            resolver.native.StatementProbeError, resolver.native.NativeError, resolver.native.CaptureError, resolver.capture.StatementCoverageError,
            resolver.uses.UseProbeError, resolver.uses.uses.UseProjectionError, resolver.modules.ModuleProbeError, resolver.modules.modules.ModuleProjectionError,
            loader.production.loader.LoaderJournalError, statements.extra.StatementExtraError, statements.extra.production.prior.ContextProbeError,
            statements.extra.ImportPolicyError, statements.extra.production.statements.StatementError,
            compiler.CompilerError, data.BundledCoverageError, KeyError, ValueError, TypeError):
        raise ResolverMeasurementError("isolated expanded resolver measurement processing refused") from None
    return {"schema": "ver35-resolver-native-coverage-probe-v1", "source_bundle": source.describe(), "llvm_inputs": snapshot.describe(),
            "versions": versioned, "statements": captured, "loaders": loaded, "resolvers": resolved, "merge": merged, "exports": exported,
            "coverage": summary.describe(), "lines": lines.describe(), "summary_correspondence": "exact-normalized-bytes",
            "measurement_status": "measured-instrumented-thirteen-statement-seven-loader-twelve-resolver-fixtures",
            "scope": "two-source-producer-thirteen-statement-seven-loader-twelve-resolver-fixtures-only", "other_producer_modes": "not-measured",
            "mapping_completeness": "not-established", "summary_reconciliation": "not-established", "measurement_origin": "local-tools-not-authenticated",
            "production_artifact_coverage": "not-established", "sdk_compiler_library_coverage": "not-measured", "branch_coverage": "not-measured",
            "region_coverage": "not-measured", "semantic_completeness": "not-established", "effect_closure": "not-established",
            "source_native_binding": "local-owned-context-only", "physical_read_observation": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
