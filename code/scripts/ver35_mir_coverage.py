"""Nine fixed production/instrumented peers; opaque profiles stay unmeasured.

This application owns the fresh structured MIR premises and both builds.
Neither caller-selected source/commands nor restored native/profile reports
can enter. Original definition-only capture remains a separate closed surface.
Matching ordinary outputs is finite correspondence, never effects or origin
authentication. LLVM interpretation follows separately. VER35bx.
"""

from __future__ import annotations

import hashlib

import ver35_definition_probe as definition_probe
import ver35_mir_driver_probe as mir_probe
import ver35_mir_json_probe as production
import ver35_mir_refusal as refusal
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError

compiler, builder = definition_probe.compiler, definition_probe.builder


class MirCoverageError(Exception):
    """Fixed refusal without native/profile/source/diagnostic bytes or paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def _plans(reference):
    # Only owned production data supplies peer identities, never source/paths.
    # The source bytes and target roles are selected by this fixed application.
    mir = reference["legacy_mir"]
    definitions = mir["inventory_fixtures"]
    result = []
    for name in ("valid", "unsupported", "type-error", "argument-error"):
        result.append(("definition-driver-"+name, "input/definition-fixture.rs", definition_probe.FIXTURES[name],
                       definitions["runtime"][name], definitions["fixtures"][name]))
    for name in ("valid", "unsupported", "type-error", "definition-budget"):
        result.append(("typed-mir-"+name, "input/mir-fixture.rs", mir_probe.FIXTURES[name],
                       mir["runtime"][name], mir["fixtures"][name]))
    result.append(("typed-mir-json-type-error", "input/mir-fixture.rs", refusal.SOURCE,
                   reference["runtime"], reference["refusal"]["source"]))
    return tuple(result)


def probe_mir_coverage(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_sha256": source_sha256, "docker": docker}
    try:
        reference = production.probe_mir_json_refusal(**arguments)
        built = builder.build_definition_coverage_driver(**arguments)
        definitions = reference["legacy_mir"]["inventory_fixtures"]
        production_build = definitions["build"]
        original, driver = _native(production_build, instrumented=False), _native(built, instrumented=True)
        if (original == driver or any(_identity(original) != identity for identity in (
                reference["driver"], reference["legacy_mir"]["driver"], definitions["driver"]))
                or built["source"]["sha256"] != source_sha256
                or any(built[key] != production_build[key] for key in ("source", "metadata", "support", "tools", "llvm_linker_input"))):
            raise MirCoverageError("MIR coverage native source or build context differs")
        plans = _plans(reference)
        if len(plans) != 9 or {case for case, *_ in plans} != compiler.MIR_COVERAGE_RUNS:
            raise MirCoverageError("MIR coverage fixed profile set differs")
        if any(_identity(source) != identity for _, _, source, _, identity in plans):
            raise MirCoverageError("MIR coverage fixed source identity differs")
    except (production.MirJSONProbeError, builder.DriverError, DefinitionCoverageError, CaptureError,
            NativeError, KeyError, ValueError, TypeError):
        raise MirCoverageError("MIR coverage owned build admission refused") from None
    runtime = {}
    try:
        for case, path, source, expected, _ in plans:
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, path: source}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]),
                (case,), docker=docker, capture="mir-coverage"
            )
            if any(result[key] != expected[key] for key in ("tools", "cases", "invocations")):
                raise MirCoverageError("MIR coverage finite output or runtime context differs")
            runtime[case] = result
    except (compiler.CompilerError, KeyError, ValueError, TypeError):
        raise MirCoverageError("isolated instrumented MIR fixture refused") from None
    return {"schema": "ver35-mir-coverage-probe-v1", "production": reference, "build": built,
            "driver": _identity(driver), "runtime": runtime,
            "fixtures": {case: _identity(source) for case, _, source, _, _ in plans},
            "diagnostic_only": True, "profile_format": "not-validated", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "semantic_completeness": "not-established",
            "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
