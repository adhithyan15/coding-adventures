"""Own a fresh MIR probe and one closed structured fixed-error runtime.

Original rendered-text controls keep their earlier weaker status. The new
mode's byte/root/span correspondence is finite evidence under existing host/
tool trust assumptions, never authenticated capability honesty. VER35bw.
"""

from __future__ import annotations

import hashlib

import ver35_mir_driver_probe as prior
import ver35_mir_refusal as refusal
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

compiler = prior.compiler
CASE = "typed-mir-json-type-error"


class MirJSONProbeError(Exception):
    """Fixed refusal without raw streams, source/native bytes or private paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def probe_mir_json_refusal(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        fixed = prior.probe_typed_mir(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                       source_sha256=source_sha256, docker=docker)
        inventory = fixed["inventory_fixtures"]
        built = inventory["build"]
        driver = _native(built, instrumented=False)
        if (_identity(driver) != fixed["driver"] or _identity(driver) != inventory["driver"]
                or built["source"]["sha256"] != source_sha256):
            raise MirJSONProbeError("structured MIR native source context differs")
    except (prior.MirDriverError, DefinitionCoverageError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise MirJSONProbeError("structured MIR build admission refused") from None
    try:
        inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/mir-fixture.rs": refusal.SOURCE}
        result = compiler._compiler_session(
            toolchain, lambda root, run: _runtime_assets(root, run, inputs, built["tools"]), (CASE,), docker=docker
        )
        if (result["tools"] != fixed["runtime"]["valid"]["tools"]
                or result["tools"] != inventory["runtime"]["valid"]["tools"]):
            raise MirJSONProbeError("structured MIR runtime context differs")
        payload = _stream(result["cases"][CASE]["streams"]["stderr"], compiler.MAX_CAPTURE)
        matched = refusal.require_mir_type_error(payload)
    except (compiler.CompilerError, CaptureError, refusal.MirRefusalError, KeyError, ValueError, TypeError):
        raise MirJSONProbeError("isolated structured MIR control refused") from None
    return {"schema": "ver35-mir-json-probe-v1", "legacy_mir": fixed, "driver": _identity(driver),
            "runtime": result, "refusal": matched.describe(), "source_correspondence": "owned-fixed-fixture",
            "producer_origin": "not-authenticated", "semantic_completeness": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
