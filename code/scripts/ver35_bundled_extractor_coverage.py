"""Nineteen original extractor peers retain opaque profiles and error strength.

Source is admitted before tools. Both native roles and every finite packet
come from this call's owners; neither matching output nor a profile grants
source/SDK/effect/origin authority or upgrades a weaker rendered error.
VER35do.
"""

from __future__ import annotations

import copy

import ver35_bundled_extractor_probe as production
import ver35_statement_coverage as capture

native, structured = production.native, production.structured
builder, sources, compiler = production.builder, production.sources, production.compiler
_identity = production._identity
MODE = "bundled-extractor-coverage"
SCHEMA = "ver35-instrumented-bundled-extractor-session-v1"
ALIAS = "verified-bundled-native-at-fixed-extractor-path"


class BundledExtractorCoverageError(Exception):
    """Fixed refusal without native/source/profile/diagnostic bytes or paths."""


def _reference(reference, source):
    original = native._native(reference["build"], source)
    fixtures = production._fixtures()
    if (reference["schema"] != "ver35-bundled-extractor-probe-v1" or reference["source_bundle"] != source.describe()
            or reference["driver"] != _identity(original) or reference["native_binary_alias"] != ALIAS
            or tuple(reference["runtime"]) != tuple(fixtures)
            or reference["fixtures"] != {case: {path: _identity(raw) for path, raw in files.items()} for case, files in fixtures.items()}
            or reference["scripts"] != {case: compiler._script(case) for case in fixtures}
            or reference["legacy_error_premise"] != "rendered-text-only"
            or reference["structured_error_premise"] != "fixed-source-direct-primary-data"):
        raise BundledExtractorCoverageError("extractor coverage production source or native context differs")
    observations, catalog = {}, None
    for case in fixtures:
        run = reference["runtime"][case]
        observed = production._observe(case, run)
        if observed is not None:
            observations[case] = observed
        if catalog is None:
            catalog = copy.deepcopy(run["tools"])
        if run["tools"] != catalog or any(identity != reference["build"]["tools"].get(path) for path, identity in run["tools"].items()):
            raise BundledExtractorCoverageError("extractor coverage production tool context differs")
    if reference["observations"] != observations:
        raise BundledExtractorCoverageError("extractor coverage recomputed production observations differ")
    return original


def probe_bundled_extractor_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_bundle_sha256": source_bundle_sha256, "docker": docker}
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        reference = production.probe_bundled_extractor(**arguments)
        original = _reference(reference, source)
        built = builder.build_bundled_definition_coverage_driver(**arguments)
        driver = capture._instrumented(built, source)
        if original == driver or any(built[key] != reference["build"][key] for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input")):
            raise BundledExtractorCoverageError("extractor coverage separate source-identical build differs")
        fixtures, runtime = production._fixtures(), {}
        for case, files in fixtures.items():
            inputs = {"opt/rust/bin/ver35-definition-driver": driver} | files
            staged = []

            def stage(root, run, inputs=inputs, staged=staged):
                payloads, tools = native._runtime_assets(root, run, inputs, built["tools"])
                staged.append(copy.deepcopy(tools))
                return payloads, tools

            run = compiler._compiler_session(toolchain, stage, (case,), docker=docker, capture=MODE)
            capture._admit_case(run, case, schema=SCHEMA, mode=MODE)
            if (len(staged) != 1 or run["tools"] != staged[0]
                    or any(identity != built["tools"].get(path) for path, identity in run["tools"].items())
                    or any(run[key] != reference["runtime"][case][key] for key in ("tools", "cases", "invocations"))):
                raise BundledExtractorCoverageError("extractor coverage finite peer or staged tools differ")
            runtime[case] = run
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, production.BundledExtractorError,
            native.StatementProbeError, native.NativeError, native.CaptureError, capture.StatementCoverageError,
            production.definitions.InventoryError, production.definitions.DefinitionProbeError, production.mir.ProjectionError,
            production.mir.MirDriverError, production.source_map.SourceMapError, production.externs.ExternError, production.externs.ExternProbeError,
            structured.mir_refusal.MirRefusalError, structured.refusal.FixtureRefusalError,
            compiler.CompilerError, compiler.outer.ProbeError, KeyError, ValueError, TypeError):
        raise BundledExtractorCoverageError("owned sealed-source extractor instrumented peers refused") from None
    return {"schema": "ver35-bundled-extractor-coverage-probe-v1", "production": reference, "build": built,
            "source_bundle": source.describe(), "driver": _identity(driver), "native_binary_alias": ALIAS, "runtime": runtime,
            "fixtures": {case: {path: _identity(raw) for path, raw in files.items()} for case, files in fixtures.items()},
            "scripts": {case: compiler._script(case, capture=MODE) for case in fixtures},
            "legacy_error_premise": "rendered-text-only", "structured_error_premise": "fixed-source-direct-primary-data",
            "diagnostic_only": True, "profile_format": "not-validated", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "source_binding": "not-established", "metadata_binding": "not-established",
            "source_loader_completeness": "not-established", "metadata_loader": "not-covered", "dependency_completeness": "not-established",
            "type_effect_closure": "not-established", "physical_read_observation": "not-established", "mapping_completeness": "not-established",
            "semantic_completeness": "not-established", "import_policy": "not-evaluated-for-extractor-fixtures",
            "producer_origin": "not-authenticated", "build_receipt": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
