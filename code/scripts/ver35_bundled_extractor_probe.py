"""Original extractor witnesses retain sealed roles and their distinct limits.

This host owner reuses immutable old fixtures and pure finite predicates. The
three structured errors keep their stronger fixed-primary data; old rendered
errors remain weaker. Neither establishes source/SDK/effects or release truth.
VER35dn.
"""

from __future__ import annotations

import copy

import ver35_fixture_json_probe as structured
import ver35_statement_probe as native

externs = structured.prior
source_map, mir = externs.source_probe, externs.source_probe.mir
definitions = mir.inventory_probe
builder, sources, compiler = native.builder, native.sources, native.compiler
_identity = native._identity


class BundledExtractorError(Exception):
    """Fixed refusal without source/native/projection/tool bytes or paths."""


def _fixtures():
    # Closed application inputs only, never a caller-provided file map.
    rows = {}
    for prefix, fixtures, path in (("definition-driver", definitions.FIXTURES, "input/definition-fixture.rs"),
                                   ("typed-mir", mir.FIXTURES, "input/mir-fixture.rs")):
        rows.update((prefix+"-"+name, {path: raw}) for name, raw in fixtures.items())
    rows.update(("source-map-"+name, {compiler.outer._image_path(path): raw for path, raw in files.items()})
                for name, files in source_map.FIXTURES.items())
    rows.update(("extern-"+name, {"input/extern-fixture.rs": raw}) for name, raw in externs.FIXTURES.items())
    rows.update(structured._fixtures())
    return rows


def _observe(case, result):
    values = native._case(result, case)
    if type(values[0]) is not int:
        raise BundledExtractorError("bundled extractor status integer differs")
    raw = values[3]
    if case == "definition-driver-valid":
        value = definitions.decode_inventory(raw, profile="fixed-fixture")
        definitions._premise(value)
    elif case == "typed-mir-valid":
        value = mir.decode_projection(raw, profile="fixed-fixture")
        mir._premise(value)
    elif case == "extern-valid":
        value = externs.decode_extern_projection(raw, profile="fixed-fixture")
        externs._premise(value)
    elif case == "source-map-valid":
        value = source_map.decode_source_map(raw, profile="fixed-fixture", sources=source_map.ORIGINAL)
    elif case == structured.MIR_CASE:
        value = structured.mir_refusal.require_mir_type_error(values[2])
    elif case in ("source-map-json-type-error", "extern-json-type-error"):
        value = structured.refusal.require_fixture_type_error(values[2], case=case)
    else:
        return None
    return value.describe()


def probe_bundled_extractor(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        built = builder.build_bundled_definition_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                        source_bundle_sha256=source_bundle_sha256, docker=docker)
        driver = native._native(built, source)
        fixtures, runtime, observations, catalog = _fixtures(), {}, {}, None
        for case, files in fixtures.items():
            inputs = {"opt/rust/bin/ver35-definition-driver": driver} | files
            staged = []

            def stage(root, run, inputs=inputs, staged=staged):
                payloads, tools = native._runtime_assets(root, run, inputs, built["tools"])
                staged.append(copy.deepcopy(tools))
                return payloads, tools

            result = compiler._compiler_session(toolchain, stage, (case,), docker=docker)
            observed = _observe(case, result)
            if (len(staged) != 1 or result["tools"] != staged[0]
                    or any(identity != built["tools"].get(path) for path, identity in result["tools"].items())):
                raise BundledExtractorError("bundled extractor staged or build tool context differs")
            if catalog is None:
                catalog = copy.deepcopy(result["tools"])
            elif result["tools"] != catalog:
                raise BundledExtractorError("bundled extractor selected tool catalogs differ")
            runtime[case] = result
            if observed is not None:
                observations[case] = observed
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, native.StatementProbeError,
            native.NativeError, native.CaptureError, definitions.InventoryError, definitions.DefinitionProbeError,
            mir.ProjectionError, mir.MirDriverError, source_map.SourceMapError, externs.ExternError, externs.ExternProbeError,
            structured.mir_refusal.MirRefusalError, structured.refusal.FixtureRefusalError,
            compiler.CompilerError, compiler.outer.ProbeError, KeyError, ValueError, TypeError):
        raise BundledExtractorError("owned sealed-source original extractor controls refused") from None
    return {"schema": "ver35-bundled-extractor-probe-v1", "source_bundle": source.describe(), "build": built, "driver": _identity(driver),
            "native_binary_alias": "verified-bundled-native-at-fixed-extractor-path", "runtime": runtime, "observations": observations,
            "fixtures": {case: {path: _identity(raw) for path, raw in files.items()} for case, files in fixtures.items()},
            "scripts": {case: compiler._script(case) for case in fixtures}, "legacy_error_premise": "rendered-text-only",
            "structured_error_premise": "fixed-source-direct-primary-data", "diagnostic_only": True, "native_coverage": "not-measured",
            "source_binding": "not-established", "metadata_binding": "not-established", "source_loader_completeness": "not-established",
            "metadata_loader": "not-covered", "dependency_completeness": "not-established", "type_effect_closure": "not-established",
            "physical_read_observation": "not-established", "mapping_completeness": "not-established", "semantic_completeness": "not-established",
            "import_policy": "not-evaluated-for-extractor-fixtures", "producer_origin": "not-authenticated", "build_receipt": "not-authenticated",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
