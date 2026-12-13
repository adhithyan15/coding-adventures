"""Original resolver witnesses use a sealed native role, not a flat receipt.

Each use or module packet owns its finite namespace observations. Unknowns
and missing tables remain data; numeric IDs from two invocations never join.
The application admits source before tools and grants no release authority.
VER35dk.
"""

from __future__ import annotations

import copy

import ver35_module_probe as modules
import ver35_statement_probe as native

uses = modules.prior
builder, sources, compiler = native.builder, native.sources, native.compiler
_identity = native._identity
FIXTURES = {"use": uses.FIXTURES, "module": modules.FIXTURES}


class BundledResolverError(Exception):
    """Fixed refusal without native/source/projection/tool bytes or paths."""


def _observe(family, name, result):
    values = native._case(result, family+"-"+name)
    if type(values[0]) is not int:
        raise BundledResolverError("bundled resolver status integer differs")
    if family == "use" and name in ("valid", "std", "unknown"):
        projection = uses.uses.decode_use_projection(values[3], profile="fixed-fixture")
        uses._obligations(projection, name)
    elif family == "module" and name in ("valid", "std", "ambiguous"):
        projection = modules.modules.decode_module_projection(values[3], profile="fixed-fixture")
        modules._obligations(projection, name)
    else:
        return None
    return projection.describe()


def probe_bundled_resolver(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        built = builder.build_bundled_definition_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                        source_bundle_sha256=source_bundle_sha256, docker=docker)
        driver = native._native(built, source)
        runtime, projections, catalog = {}, {}, None
        for family, fixtures in FIXTURES.items():
            runtime[family], projections[family] = {}, {}
            for name, raw in fixtures.items():
                case = family+"-"+name
                inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/"+family+"-fixture.rs": raw}
                staged = []

                def stage(root, run, inputs=inputs, staged=staged):
                    payloads, tools = native._runtime_assets(root, run, inputs, built["tools"])
                    staged.append(copy.deepcopy(tools))
                    return payloads, tools

                result = compiler._compiler_session(toolchain, stage, (case,), docker=docker)
                observed = _observe(family, name, result)
                if (len(staged) != 1 or result["tools"] != staged[0]
                        or any(identity != built["tools"].get(path) for path, identity in result["tools"].items())):
                    raise BundledResolverError("bundled resolver staged or build tool context differs")
                if catalog is None:
                    catalog = copy.deepcopy(result["tools"])
                elif result["tools"] != catalog:
                    raise BundledResolverError("bundled resolver selected tool catalogs differ")
                runtime[family][name] = result
                if observed is not None:
                    projections[family][name] = observed
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, native.StatementProbeError,
            native.NativeError, native.CaptureError, uses.UseProbeError, uses.uses.UseProjectionError,
            modules.ModuleProbeError, modules.modules.ModuleProjectionError, compiler.CompilerError, KeyError, ValueError, TypeError):
        raise BundledResolverError("owned sealed-source resolver controls refused") from None
    return {"schema": "ver35-bundled-resolver-probe-v1", "source_bundle": source.describe(), "build": built, "driver": _identity(driver),
            "native_binary_alias": "verified-bundled-native-at-fixed-resolver-path", "runtime": runtime, "projections": projections,
            "fixtures": {family: {name: _identity(raw) for name, raw in fixtures.items()} for family, fixtures in FIXTURES.items()},
            "scripts": {family: {name: compiler._script(family+"-"+name) for name in fixtures} for family, fixtures in FIXTURES.items()},
            "diagnostic_only": True, "native_coverage": "not-measured", "source_binding": "not-established", "metadata_binding": "not-established",
            "source_loader_completeness": "not-established", "metadata_loader": "not-covered", "dependency_completeness": "not-established",
            "type_effect_closure": "not-established", "physical_read_observation": "not-established", "semantic_completeness": "not-established",
            "import_policy": "not-evaluated-for-resolver-fixtures", "producer_origin": "not-authenticated", "build_receipt": "not-authenticated",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
