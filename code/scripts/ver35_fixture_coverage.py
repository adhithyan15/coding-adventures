"""Nineteen fixed instrumented peers collect opaque profiles, not coverage.

Own both builds and every source/ordinary peer. SourceMap's support sources
matter as much as its root: comparing only a root digest would leave the
instrumented program's complete fixed input context unbound. LLVM profile
interpretation is separate subsequent work. VER35cb.
"""

from __future__ import annotations

import hashlib

import ver35_definition_probe as definitions
import ver35_fixture_json_probe as production
import ver35_mir_driver_probe as mir_probe
import ver35_source_map_probe as source_probe
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError

compiler, builder = definitions.compiler, definitions.builder


class FixtureCoverageError(Exception):
    """Fixed refusal without profile/native/source bytes, streams or paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def _identities(sources):
    return {path: _identity(raw) for path, raw in sources.items()}


def _plans(reference):
    extern = reference["legacy_extern"]
    source = extern["source_fixtures"]
    mir = source["mir_fixtures"]
    inventory = mir["inventory_fixtures"]
    plans = []
    for name, raw in definitions.FIXTURES.items():
        plans.append(("definition-driver-"+name, {"input/definition-fixture.rs": raw}, inventory["runtime"][name],
                      {"input/definition-fixture.rs": inventory["fixtures"][name]}))
    for name, raw in mir_probe.FIXTURES.items():
        plans.append(("typed-mir-"+name, {"input/mir-fixture.rs": raw}, mir["runtime"][name],
                      {"input/mir-fixture.rs": mir["fixtures"][name]}))
    for name, sources in source_probe.FIXTURES.items():
        plans.append(("source-map-"+name, {compiler.outer._image_path(path): raw for path, raw in sources.items()},
                      source["runtime"][name], {compiler.outer._image_path(path): identity
                                                 for path, identity in source["fixtures"][name].items()}))
    for name, raw in production.prior.FIXTURES.items():
        plans.append(("extern-"+name, {"input/extern-fixture.rs": raw}, extern["runtime"][name],
                      {"input/extern-fixture.rs": extern["fixtures"][name]}))
    for case, sources in production._fixtures():
        reported = reference["refusals"][case]
        if case == production.MIR_CASE:
            identities = {"input/mir-fixture.rs": reported["source"]}
        else:
            roles = (("root", "input/source-fixture.rs"), ("module", "input/source_module.rs")) if case == "source-map-json-type-error" else (
                ("root", "input/extern-fixture.rs"),)
            if tuple(row["role"] for row in reported["sources"]) != tuple(role for role, _ in roles):
                raise FixtureCoverageError("fixture coverage structured source roles differ")
            identities = {path: {"length": row["length"], "sha256": row["sha256"]}
                          for (_, path), row in zip(roles, reported["sources"], strict=True)}
        plans.append((case, sources, reference["runtime"][case], identities))
    return tuple(plans)


def probe_fixture_coverage(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_sha256": source_sha256, "docker": docker}
    try:
        reference = production.probe_fixture_json_refusals(**arguments)
        built = builder.build_definition_coverage_driver(**arguments)
        extern = reference["legacy_extern"]
        source = extern["source_fixtures"]
        mir = source["mir_fixtures"]
        inventory = mir["inventory_fixtures"]
        production_build = inventory["build"]
        original, driver = _native(production_build, instrumented=False), _native(built, instrumented=True)
        if (reference["schema"] != "ver35-fixture-json-probe-v1" or original == driver
                or any(_identity(original) != view["driver"] for view in (reference, extern, source, mir, inventory))
                or built["source"]["sha256"] != source_sha256
                or any(built[key] != production_build[key] for key in ("source", "metadata", "support", "tools", "llvm_linker_input"))):
            raise FixtureCoverageError("fixture coverage native source or build context differs")
        plans = _plans(reference)
        if len(plans) != 19 or {case for case, *_ in plans} != compiler.FIXTURE_COVERAGE_RUNS:
            raise FixtureCoverageError("fixture coverage fixed profile set differs")
        if any(_identities(sources) != identities for _, sources, _, identities in plans):
            raise FixtureCoverageError("fixture coverage fixed source identities differ")
    except (production.FixtureJSONProbeError, builder.DriverError, DefinitionCoverageError, CaptureError,
            NativeError, KeyError, ValueError, TypeError):
        raise FixtureCoverageError("fixture coverage owned build admission refused") from None
    runtime = {}
    try:
        for case, sources, expected, _ in plans:
            inputs = {"opt/rust/bin/ver35-definition-driver": driver} | sources
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]),
                (case,), docker=docker, capture="fixture-coverage"
            )
            if any(result[key] != expected[key] for key in ("tools", "cases", "invocations")):
                raise FixtureCoverageError("fixture coverage finite output or runtime context differs")
            runtime[case] = result
    except (compiler.CompilerError, KeyError, ValueError, TypeError):
        raise FixtureCoverageError("isolated instrumented fixture refused") from None
    return {"schema": "ver35-fixture-coverage-probe-v1", "production": reference, "build": built,
            "driver": _identity(driver), "runtime": runtime,
            "fixtures": {case: _identities(sources) for case, sources, _, _ in plans},
            "diagnostic_only": True, "profile_format": "not-validated", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "semantic_completeness": "not-established",
            "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
