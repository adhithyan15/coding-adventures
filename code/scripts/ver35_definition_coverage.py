"""Collect opaque profiles for four fixed fixtures, never production coverage.

The application owns each build in this invocation. Neither a restored report
nor caller-selected native bytes can enter this assembler. Matching finite
output is useful correspondence, not a semantic or authenticated receipt.
Native LLVM profile interpretation remains a later isolated step. VER35bo.
"""

from __future__ import annotations

import hashlib
from dataclasses import asdict

import ver35_definition_probe as production
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError, project_elf64
from ver35_installed_capture import CaptureError, _stream

compiler, builder = production.compiler, production.builder
BUILD = "trusted-definition-coverage-build"


class DefinitionCoverageError(Exception):
    """Fixed refusal without raw output, native/profile bytes or local paths."""


def _identity(payload):
    return {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}


def _native(built, *, instrumented):
    case = BUILD if instrumented else "trusted-definition-driver-build"
    schema = "ver35-definition-coverage-driver-build-v1" if instrumented else "ver35-definition-driver-build-v1"
    kind = "instrumented-local-definition-extractor" if instrumented else "typed-local-definition-extractor"
    if (built["schema"] != schema or built["driver_kind"] != kind or set(built["cases"]) != {case}
            or type(built["tools"]) is not dict or not built["tools"]):
        raise DefinitionCoverageError("definition coverage build role differs")
    native = built["cases"][case]
    raw = _stream(native["streams"]["artifact"], compiler._frame_limits(case)[1])
    if asdict(project_elf64(raw, architecture="x86_64")) != native["native_projection"]:
        raise DefinitionCoverageError("definition coverage native projection differs")
    return raw


def probe_definition_coverage(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_sha256": source_sha256, "docker": docker}
    try:
        reference = production.probe_definition_driver(**arguments)
        built = builder.build_definition_coverage_driver(**arguments)
        original, driver = _native(reference["build"], instrumented=False), _native(built, instrumented=True)
        if (_identity(original) != reference["driver"] or original == driver
                or built["source"]["sha256"] != source_sha256
                or any(built[key] != reference["build"][key]
                       for key in ("source", "metadata", "support", "tools", "llvm_linker_input"))):
            raise DefinitionCoverageError("definition coverage source or build context differs")
    except (production.DefinitionProbeError, builder.DriverError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise DefinitionCoverageError("definition coverage build admission refused") from None
    runtime = {}
    try:
        for name, fixture in production.FIXTURES.items():
            case = "definition-driver-" + name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/definition-fixture.rs": fixture}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]),
                (case,), docker=docker, capture="definition-coverage"
            )
            expected = reference["runtime"][name]
            if (result["tools"] != expected["tools"] or result["cases"] != expected["cases"]
                    or result["invocations"] != expected["invocations"]):
                raise DefinitionCoverageError("definition coverage finite output or runtime context differs")
            runtime[name] = result
    except (compiler.CompilerError, KeyError, ValueError, TypeError):
        raise DefinitionCoverageError("isolated definition coverage fixture refused") from None
    return {"schema": "ver35-definition-coverage-probe-v1", "production": reference, "build": built,
            "driver": _identity(driver), "runtime": runtime, "diagnostic_only": True,
            "profile_format": "not-validated", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "semantic_completeness": "not-established",
            "build_receipt": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
