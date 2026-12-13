"""Own fresh extern premises and three separately staged structured controls.

Fixed SourceMap, extern and MIR diagnostic witnesses remain unauthenticated
data. No caller report/source/native bytes enter this application. Existing
runtime adapters own confinement, exact selected tools and teardown. VER35ca.
"""

from __future__ import annotations

import hashlib

import ver35_extern_probe as prior
import ver35_fixture_refusal as refusal
import ver35_mir_refusal as mir_refusal
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

compiler = prior.compiler
MIR_CASE = "typed-mir-json-type-error"


class FixtureJSONProbeError(Exception):
    """Fixed refusal without native/source bytes, streams or private paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def _fixtures():
    # Fresh closed dictionaries on every call; no application argument can
    # select a broader source tree, output, native mode or compiler flag.
    return ((MIR_CASE, {"input/mir-fixture.rs": mir_refusal.SOURCE}),
            ("source-map-json-type-error", {"input/source-fixture.rs": refusal.SOURCE_MAP_ROOT,
                                            "input/source_module.rs": refusal.SOURCE_MAP_MODULE}),
            ("extern-json-type-error", {"input/extern-fixture.rs": refusal.EXTERN_ROOT}))


def _run_controls(*, toolchain, built, driver, tool_catalogs, docker):
    # A private composition seam, never a public arbitrary-native/source API.
    # Both public owners independently admit their source and nested premises.
    runtime, matched = {}, {}
    try:
        if (type(driver) is not bytes or _native(built, instrumented=False) != driver
                or type(tool_catalogs) is not tuple or len(tool_catalogs) not in (4, 7)
                or any(type(catalog) is not dict or not catalog for catalog in tool_catalogs)
                or any(catalog != tool_catalogs[0] for catalog in tool_catalogs)):
            raise FixtureJSONProbeError("structured fixture runtime context differs")
        for case, sources in _fixtures():
            inputs = {"opt/rust/bin/ver35-definition-driver": driver} | sources
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]),
                (case,), docker=docker
            )
            if result["tools"] != tool_catalogs[0]:
                raise FixtureJSONProbeError("structured fixture runtime context differs")
            payload = _stream(result["cases"][case]["streams"]["stderr"], compiler.MAX_CAPTURE)
            value = (mir_refusal.require_mir_type_error(payload) if case == MIR_CASE
                     else refusal.require_fixture_type_error(payload, case=case))
            matched[case], runtime[case] = value.describe(), result
    except (compiler.CompilerError, DefinitionCoverageError, NativeError, CaptureError, refusal.FixtureRefusalError, mir_refusal.MirRefusalError,
            KeyError, ValueError, TypeError):
        raise FixtureJSONProbeError("isolated structured fixture control refused") from None
    return runtime, matched


def probe_fixture_json_refusals(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        fixed = prior.probe_extern_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                          source_sha256=source_sha256, docker=docker)
        source = fixed["source_fixtures"]
        mir = source["mir_fixtures"]
        inventory = mir["inventory_fixtures"]
        views = (fixed, source, mir, inventory)
        built = inventory["build"]
        driver = _native(built, instrumented=False)
        if (any(_identity(driver) != view["driver"] for view in views)
                or built["source"]["sha256"] != source_sha256):
            raise FixtureJSONProbeError("structured fixture native source context differs")
    except (prior.ExternProbeError, DefinitionCoverageError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise FixtureJSONProbeError("structured fixture build admission refused") from None
    try:
        catalogs = tuple(view["runtime"]["valid"]["tools"] for view in views)
    except (KeyError, ValueError, TypeError):
        raise FixtureJSONProbeError("isolated structured fixture control refused") from None
    runtime, matched = _run_controls(toolchain=toolchain, built=built, driver=driver, tool_catalogs=catalogs, docker=docker)
    return {"schema": "ver35-fixture-json-probe-v1", "legacy_extern": fixed, "driver": _identity(driver),
            "runtime": runtime, "refusals": matched, "source_correspondence": "owned-fixed-fixtures",
            "producer_origin": "not-authenticated", "semantic_completeness": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
