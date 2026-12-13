"""Join twenty named owned profile roles only after exact native correspondence.

Two fresh owners retain separate production references. Reproducibility is
checked by original native bytes and build context, never assumed from names.
LLVM parses profiles only in existing isolated roots; summary and physical-line
units remain distinct. Correspondence is not source/effect/origin qualification.
VER35di.
"""

from __future__ import annotations

import ver35_bundled_loader_coverage as loader
import ver35_statement_extra_native_coverage as prior

base, statements = prior.base, prior.capture
builder, sources, compiler, data = prior.builder, prior.sources, prior.compiler, prior.data
_identity, _stream = prior._identity, prior._stream
MERGE = compiler.BUNDLED_LLVM_LOADER_MERGE
MERGE_CASES = (MERGE, "llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed")


class StatementLoaderMeasurementError(Exception):
    """Fixed refusal without native/profile/source/report bytes or paths."""


def _profiles(captured, loaded, source, tools):
    retained, profiles = prior._profiles(captured, source, tools)
    original = loader._reference(loaded["production"], source)
    driver = loader.capture._instrumented(loaded["build"], source)
    statement_build = captured["original"]["build"]
    production = captured["original"]["production"]["build"]
    if (original != loader.native._native(production, source) or driver != retained
            or loaded["schema"] != "ver35-bundled-loader-coverage-probe-v1" or loaded["source_bundle"] != source.describe()
            or loaded["driver"] != _identity(driver) or loaded["native_binary_alias"] != loader.ALIAS
            or set(loaded["runtime"]) != set(loader.prior.FIXTURES)
            or loaded["fixtures"] != {name: _identity(raw) for name, raw in loader.prior.FIXTURES.items()}
            or loaded["module"] != _identity(loader.prior.MODULE) or loaded["synthetic_denied_file"] != _identity(loader.prior.DENIED)
            or loaded["scripts"] != {name: compiler._script("loader-"+name, capture=loader.MODE) for name in loader.prior.FIXTURES}
            or any(loaded["build"][key] != statement_build[key] or loaded["production"]["build"][key] != production[key]
                   for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input"))):
        raise StatementLoaderMeasurementError("statement loader original native or build roles differ")
    total = sum(map(len, profiles.values()))
    for name in loader.prior.FIXTURES:
        case = "loader-"+name
        run, expected = loaded["runtime"][name], loaded["production"]["runtime"][name]
        loader.capture._admit_case(run, case, schema=loader.SCHEMA, mode=loader.MODE)
        if run["tools"] != tools or any(run[key] != expected[key] for key in ("tools", "cases", "invocations")):
            raise StatementLoaderMeasurementError("statement loader finite peer or tool context differs")
        raw = _stream(run["coverage_profiles"][case]["raw_profile"], 512*1024)
        total += len(raw)
        if total > base.MAX_PROFILES:
            raise StatementLoaderMeasurementError("statement loader aggregate profile budget differs")
        profiles["input/profiles/"+case+".profraw"] = raw
    return driver, profiles


def probe_statement_loader_native_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, llvm_pins, llvm_root, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        snapshot = base.snapshot_llvm_tools(llvm_pins, artifact_root=llvm_root)
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, base.LLVMToolsError, OSError, ValueError, TypeError):
        raise StatementLoaderMeasurementError("statement loader source or LLVM input admission refused") from None
    try:
        versioned = base._session(toolchain, snapshot, base.llvm.CASES, inputs={}, docker=docker)
        arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                     "source_bundle_sha256": source_bundle_sha256, "docker": docker}
        captured = statements.probe_statement_extra_coverage(**arguments)
        loaded = loader.probe_bundled_loader_coverage(**arguments)
        tools = versioned["tools"]
        driver, profiles = _profiles(captured, loaded, source, tools)
        inputs = profiles | {"input/profiles/valid.profraw": profiles["input/profiles/statement-categories-valid.profraw"],
                             "input/profiles/malformed.profraw": b"\0"}
        merged = base._session(toolchain, snapshot, MERGE_CASES, inputs=inputs, docker=docker)
        if merged["tools"] != tools:
            raise StatementLoaderMeasurementError("statement loader merge tools differ")
        profile = _stream(merged["cases"][MERGE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        members = {row.name: row.payload for row in source.bundle.members}
        export_inputs = {"input/merged.profdata": profile, "input/bundled-definition-driver.coverage": driver,
                         "input/producer-src/manifest.json": source.bundle.canonical} | {"input/producer-src/"+name: raw for name, raw in members.items()}
        exported = {}
        for case in base.EXPORTS:
            run = base._session(toolchain, snapshot, (case,), inputs=export_inputs, docker=docker)
            if run["tools"] != tools:
                raise StatementLoaderMeasurementError("statement loader export tools differ")
            exported[case] = run
        summary_raw = _stream(exported[base.EXPORTS[0]]["cases"][base.EXPORTS[0]]["streams"]["stdout"], data.MAX_SUMMARY)
        lines_raw = _stream(exported[base.EXPORTS[1]]["cases"][base.EXPORTS[1]]["streams"]["stdout"], data.MAX_DETAIL)
        arguments = {"manifest": source.bundle.canonical, "source_members": members, "expected_sha256": source_bundle_sha256}
        summary = data.decode_bundled_summary(summary_raw, **arguments)
        lines = data.decode_bundled_lines(lines_raw, **arguments)
        if lines.summary != summary_raw:
            raise StatementLoaderMeasurementError("statement loader normalized summary correspondence differs")
    except (base.BundledMeasurementError, prior.ExtraMeasurementError, statements.ExtraCoverageError, loader.BundledLoaderCoverageError,
            loader.production.BundledLoaderError, loader.native.StatementProbeError, loader.capture.StatementCoverageError,
            loader.native.NativeError, loader.native.CaptureError, loader.production.loader.LoaderJournalError,
            statements.extra.StatementExtraError, statements.extra.production.prior.ContextProbeError, statements.extra.ImportPolicyError,
            statements.extra.production.statements.StatementError, compiler.CompilerError, data.BundledCoverageError, KeyError, ValueError, TypeError):
        raise StatementLoaderMeasurementError("isolated statement loader measurement processing refused") from None
    return {"schema": "ver35-statement-loader-native-coverage-probe-v1", "source_bundle": source.describe(), "llvm_inputs": snapshot.describe(),
            "versions": versioned, "statements": captured, "loaders": loaded, "merge": merged, "exports": exported,
            "coverage": summary.describe(), "lines": lines.describe(), "summary_correspondence": "exact-normalized-bytes",
            "measurement_status": "measured-instrumented-thirteen-statement-seven-loader-fixtures",
            "scope": "two-source-producer-thirteen-statement-seven-loader-fixtures-only", "other_producer_modes": "not-measured",
            "mapping_completeness": "not-established", "summary_reconciliation": "not-established", "measurement_origin": "local-tools-not-authenticated",
            "production_artifact_coverage": "not-established", "sdk_compiler_library_coverage": "not-measured", "branch_coverage": "not-measured",
            "region_coverage": "not-measured", "semantic_completeness": "not-established", "effect_closure": "not-established",
            "source_native_binding": "local-owned-context-only", "physical_read_observation": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
