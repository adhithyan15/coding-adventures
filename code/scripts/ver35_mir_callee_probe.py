"""Own fourteen fixed compiler frames, preserving every unresolved obligation.

The compiler catalog supplies structural identities for projected external
FnDef calls. It cannot resolve generic instances or certify their effects.
This application assembles existing confined services; the pure receivers
acquire no native backend. No caller report or source override. VER35cj.
"""

from __future__ import annotations

import ver35_mir_callee_refusal as refusal
import ver35_mir_callees as callees
import ver35_mir_json_probe as prior
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

compiler = prior.compiler
FIXTURES = prior.prior.FIXTURES
_identity = prior._identity


class MirCalleeProbeError(Exception):
    """Fixed refusal without raw source, native bytes, diagnostics or paths."""


def _run_controls(*, toolchain, built, driver, old_mir, tool_catalogs, docker):
    # Only the two owning applications use this fixed private seam. Neither
    # public entry accepts restored reports, native bytes or source overrides.
    runtime, projection, matched = {}, None, None
    try:
        if (type(driver) is not bytes or _native(built, instrumented=False) != driver
                or type(tool_catalogs) is not tuple or len(tool_catalogs) not in (3, 10)
                or any(type(catalog) is not dict or not catalog for catalog in tool_catalogs)
                or any(catalog != tool_catalogs[0] for catalog in tool_catalogs)):
            raise MirCalleeProbeError("MIR callee runtime context differs")
        callees.mir.decode_projection(old_mir, profile="fixed-fixture")
        for name, fixture in FIXTURES.items():
            case = "mir-callees-" + name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/mir-fixture.rs": fixture}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]),
                (case,), docker=docker
            )
            if result["tools"] != tool_catalogs[0]:
                raise MirCalleeProbeError("MIR callee runtime context differs")
            if name == "valid":
                payload = _stream(result["cases"][case]["streams"]["artifact"], compiler.MAX_CAPTURE)
                projection = callees.decode_callees(payload, profile="fixed-fixture")
                if not projection.definitions or projection.mir.canonical != old_mir:
                    raise MirCalleeProbeError("MIR callee embedded snapshot differs")
            elif name == "type-error":
                payload = _stream(result["cases"][case]["streams"]["stderr"], compiler.MAX_CAPTURE)
                matched = refusal.require_callee_type_error(payload)
            runtime[name] = result
    except (compiler.CompilerError, DefinitionCoverageError, NativeError, CaptureError, callees.CalleeError, callees.mir.ProjectionError, refusal.CalleeRefusalError, KeyError, ValueError, TypeError):
        raise MirCalleeProbeError("isolated MIR callee controls refused") from None
    return runtime, projection.describe(), matched.describe()


def probe_mir_callees(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        reference = prior.probe_mir_json_refusal(toolchain=toolchain, metadata_pins=metadata_pins,
                                                support_pins=support_pins, source_sha256=source_sha256, docker=docker)
        legacy = reference["legacy_mir"]
        inventory = legacy["inventory_fixtures"]
        built = inventory["build"]
        driver = _native(built, instrumented=False)
        if (any(_identity(driver) != row["driver"] for row in (reference, legacy, inventory))
                or built["source"]["sha256"] != source_sha256):
            raise MirCalleeProbeError("MIR callee native source context differs")
        old_mir = _stream(legacy["runtime"]["valid"]["cases"]["typed-mir-valid"]["streams"]["artifact"], compiler.MAX_CAPTURE)
    except (prior.MirJSONProbeError, DefinitionCoverageError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise MirCalleeProbeError("MIR callee build admission refused") from None
    try:
        catalogs = tuple(row["tools"] for row in (reference["runtime"], legacy["runtime"]["valid"], inventory["runtime"]["valid"]))
    except (KeyError, ValueError, TypeError):
        raise MirCalleeProbeError("isolated MIR callee controls refused") from None
    runtime, projection, matched = _run_controls(toolchain=toolchain, built=built, driver=driver, old_mir=old_mir,
                                                tool_catalogs=catalogs, docker=docker)
    return {"schema": "ver35-mir-callee-probe-v1", "reference": reference, "driver": _identity(driver),
            "runtime": runtime, "projection": projection, "refusal": matched,
            "fixtures": {name: _identity(value) for name, value in FIXTURES.items()},
            "source_correspondence": "owned-fixed-fixture", "producer_origin": "not-authenticated",
            "metadata_binding": "not-established", "source_binding": "not-established", "instance_resolution": "not-resolved",
            "semantic_completeness": "not-established", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
