"""Twelve resolver peers preserve exact original packets and opaque profiles.

This host owner admits source before tools and owns distinct native roles.
Unknown namespaces and absent tables remain data. Equal finite outputs do not
establish source/effect closure, authenticated origin or release authority.
VER35dl.
"""

from __future__ import annotations

import copy

import ver35_bundled_resolver_probe as production
import ver35_statement_coverage as capture

native, uses, modules = production.native, production.uses, production.modules
builder, sources, compiler = production.builder, production.sources, production.compiler
_identity = production._identity
MODE = "bundled-resolver-coverage"
SCHEMA = "ver35-instrumented-bundled-resolver-session-v1"
ALIAS = "verified-bundled-native-at-fixed-resolver-path"


class BundledResolverCoverageError(Exception):
    """Fixed refusal without native/source/profile/projection bytes or paths."""


def _reference(reference, source):
    original = native._native(reference["build"], source)
    if (reference["schema"] != "ver35-bundled-resolver-probe-v1" or reference["source_bundle"] != source.describe()
            or reference["driver"] != _identity(original) or reference["native_binary_alias"] != ALIAS
            or set(reference["runtime"]) != set(production.FIXTURES)
            or reference["fixtures"] != {family: {name: _identity(raw) for name, raw in fixtures.items()} for family, fixtures in production.FIXTURES.items()}
            or reference["scripts"] != {family: {name: compiler._script(family+"-"+name) for name in fixtures} for family, fixtures in production.FIXTURES.items()}):
        raise BundledResolverCoverageError("resolver coverage production source or native context differs")
    projections, catalog = {}, None
    for family, fixtures in production.FIXTURES.items():
        if set(reference["runtime"][family]) != set(fixtures):
            raise BundledResolverCoverageError("resolver coverage original fixture families differ")
        projections[family] = {}
        for name in fixtures:
            run = reference["runtime"][family][name]
            observed = production._observe(family, name, run)
            if observed is not None:
                projections[family][name] = observed
            if catalog is None:
                catalog = copy.deepcopy(run["tools"])
            if run["tools"] != catalog or any(identity != reference["build"]["tools"].get(path) for path, identity in run["tools"].items()):
                raise BundledResolverCoverageError("resolver coverage production tool context differs")
    if reference["projections"] != projections:
        raise BundledResolverCoverageError("resolver coverage recomputed production projections differ")
    return original


def probe_bundled_resolver_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_bundle_sha256": source_bundle_sha256, "docker": docker}
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        reference = production.probe_bundled_resolver(**arguments)
        original = _reference(reference, source)
        built = builder.build_bundled_definition_coverage_driver(**arguments)
        driver = capture._instrumented(built, source)
        if original == driver or any(built[key] != reference["build"][key] for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input")):
            raise BundledResolverCoverageError("resolver coverage separate source-identical build differs")
        runtime = {}
        for family, fixtures in production.FIXTURES.items():
            runtime[family] = {}
            for name, raw in fixtures.items():
                case = family+"-"+name
                inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/"+family+"-fixture.rs": raw}
                staged = []

                def stage(root, run, inputs=inputs, staged=staged):
                    payloads, tools = native._runtime_assets(root, run, inputs, built["tools"])
                    staged.append(copy.deepcopy(tools))
                    return payloads, tools

                run = compiler._compiler_session(toolchain, stage, (case,), docker=docker, capture=MODE)
                capture._admit_case(run, case, schema=SCHEMA, mode=MODE)
                if (len(staged) != 1 or run["tools"] != staged[0]
                        or any(identity != built["tools"].get(path) for path, identity in run["tools"].items())
                        or any(run[key] != reference["runtime"][family][name][key] for key in ("tools", "cases", "invocations"))):
                    raise BundledResolverCoverageError("resolver coverage finite peer or staged tools differ")
                runtime[family][name] = run
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, production.BundledResolverError,
            native.StatementProbeError, native.NativeError, native.CaptureError, capture.StatementCoverageError,
            uses.UseProbeError, uses.uses.UseProjectionError, modules.ModuleProbeError, modules.modules.ModuleProjectionError,
            compiler.CompilerError, KeyError, ValueError, TypeError):
        raise BundledResolverCoverageError("owned sealed-source resolver instrumented peers refused") from None
    return {"schema": "ver35-bundled-resolver-coverage-probe-v1", "production": reference, "build": built,
            "source_bundle": source.describe(), "driver": _identity(driver), "native_binary_alias": ALIAS, "runtime": runtime,
            "fixtures": {family: {name: _identity(raw) for name, raw in fixtures.items()} for family, fixtures in production.FIXTURES.items()},
            "scripts": {family: {name: compiler._script(family+"-"+name, capture=MODE) for name in fixtures} for family, fixtures in production.FIXTURES.items()},
            "diagnostic_only": True, "profile_format": "not-validated", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "source_binding": "not-established", "metadata_binding": "not-established",
            "source_loader_completeness": "not-established", "metadata_loader": "not-covered", "dependency_completeness": "not-established",
            "type_effect_closure": "not-established", "physical_read_observation": "not-established", "semantic_completeness": "not-established",
            "import_policy": "not-evaluated-for-resolver-fixtures", "producer_origin": "not-authenticated", "build_receipt": "not-authenticated",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
