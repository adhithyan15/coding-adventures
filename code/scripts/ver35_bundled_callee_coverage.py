"""Eleven original callee peers retain opaque profiles and own policies.

The original MIR reference stays a production premise. Separate snapshots
never share ordinal-ID or policy authority; finite packet equality grants no
source/effect completeness, authenticated origin or release approval. VER35dr.
"""

from __future__ import annotations

import copy

import ver35_bundled_callee_probe as production
import ver35_statement_coverage as capture

native, builder, sources, compiler = production.native, production.builder, production.sources, production.compiler
_identity = production._identity
MODE = "bundled-callee-coverage"
SCHEMA = "ver35-instrumented-bundled-callee-session-v1"
ALIAS = "verified-bundled-native-at-fixed-callee-path"


class BundledCalleeCoverageError(Exception):
    """Fixed refusal without source/native/profile/diagnostic bytes or paths."""


def _reference(reference, source):
    original = native._native(reference["build"], source)
    fixtures = production._fixtures()
    if (reference["schema"] != "ver35-bundled-callee-probe-v1" or reference["source_bundle"] != source.describe()
            or reference["driver"] != _identity(original) or reference["native_binary_alias"] != ALIAS
            or tuple(reference["runtime"]) != tuple(fixtures)
            or reference["fixtures"] != {case: {path: _identity(raw) for path, raw in files.items()} for case, files in fixtures.items()}
            or reference["scripts"] != {case: compiler._script(case) for case in fixtures}
            or reference["mir_snapshot_relation"] != "exact-original-canonical-data-only"
            or reference["import_policy_scope"] != "own-four-combined-contexts-only"):
        raise BundledCalleeCoverageError("callee coverage production source or native context differs")
    observations, catalog, mir = {}, None, None
    for case in fixtures:
        run = reference["runtime"][case]
        observed = production._observe(case, run, mir)
        if observed is not None:
            observations[case] = observed
        if case == "typed-mir-valid":
            mir = native._stream(run["cases"][case]["streams"]["artifact"], compiler.MAX_CAPTURE)
        if catalog is None:
            catalog = copy.deepcopy(run["tools"])
        if run["tools"] != catalog or any(identity != reference["build"]["tools"].get(path) for path, identity in run["tools"].items()):
            raise BundledCalleeCoverageError("callee coverage production tool context differs")
    if reference["observations"] != observations:
        raise BundledCalleeCoverageError("callee coverage recomputed production observations differ")
    return original


def probe_bundled_callee_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_bundle_sha256": source_bundle_sha256, "docker": docker}
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        reference = production.probe_bundled_callees(**arguments)
        original = _reference(reference, source)
        built = builder.build_bundled_definition_coverage_driver(**arguments)
        driver = capture._instrumented(built, source)
        if original == driver or any(built[key] != reference["build"][key] for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input")):
            raise BundledCalleeCoverageError("callee coverage separate source-identical build differs")
        fixtures = {case: files for case, files in production._fixtures().items() if case != "typed-mir-valid"}
        runtime = {}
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
                raise BundledCalleeCoverageError("callee coverage finite peer or staged tools differ")
            runtime[case] = run
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, production.BundledCalleeError,
            native.StatementProbeError, native.NativeError, native.CaptureError, capture.StatementCoverageError,
            production.mir.ProjectionError, production.mir.MirDriverError, production.callees.callees.CalleeError,
            production.callees.refusal.CalleeRefusalError, production.contexts.ContextProbeError, production.contexts.context.CalleeContextError,
            production.contexts.refusal.ContextRefusalError, compiler.CompilerError, compiler.outer.ProbeError, KeyError, ValueError, TypeError):
        raise BundledCalleeCoverageError("owned sealed-source callee instrumented peers refused") from None
    return {"schema": "ver35-bundled-callee-coverage-probe-v1", "production": reference, "build": built,
            "source_bundle": source.describe(), "driver": _identity(driver), "native_binary_alias": ALIAS, "runtime": runtime,
            "fixtures": {case: {path: _identity(raw) for path, raw in files.items()} for case, files in fixtures.items()},
            "scripts": {case: compiler._script(case, capture=MODE) for case in fixtures}, "diagnostic_only": True,
            "production_reference_role": "typed-mir-valid-production-only", "import_policy_scope": "own-production-four-combined-contexts-only",
            "profile_format": "not-validated", "measurement_status": "not-measured", "production_artifact_coverage": "not-established",
            "source_binding": "not-established", "metadata_binding": "not-established", "source_loader_completeness": "not-established",
            "metadata_loader": "not-covered", "dependency_completeness": "not-established", "instance_resolution": "not-resolved",
            "type_effect_closure": "not-established", "physical_read_observation": "not-established", "mapping_completeness": "not-established",
            "semantic_completeness": "not-established", "producer_origin": "not-authenticated", "build_receipt": "not-authenticated",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
