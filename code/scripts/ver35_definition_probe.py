"""Exercise the pinned typed extractor on fixed fixtures in separate offline roots.

This is an application assembler, not a capability analysis or release judge.
No installed source or caller-selected command is accepted. VER35ah/ag.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
import ver35_driver_build as builder
from ver35_definitions import InventoryError, decode_inventory
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError, project_elf64
from ver35_installed_capture import CaptureError, _stream

SCHEMA = "ver35-definition-driver-probe-v1"
UNSUPPORTED = b"ver35 definition kind unsupported\n"
FIXTURES = {
    "valid": (b"#[derive(Debug, PartialEq)]\npub struct Sample(pub u32);\n"
              b"impl Sample { pub fn read(&self) -> u32 { self.0 } }\n"
              b"pub const SEED: u32 = 7;\npub fn add(a: u32, b: u32) -> u32 { a.wrapping_add(b) }\n"),
    "unsupported": b"pub static VALUE: u32 = 7;\n",
    "type-error": compiler.FIXTURES["type-error"],
    "argument-error": compiler.FIXTURES["valid"],
}


class DefinitionProbeError(Exception):
    """Fixed refusal, no raw tool output, native bytes or host paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "capability_verdict": "not-evaluated", "semantic_completeness": "not-established",
            "build_receipt": "not-authenticated"}


def _premise(inventory):
    # Separate finite obligations from the generic structural receiver. Neither
    # can establish that arbitrary package definitions/effects were enumerated.
    kinds = {row.kind for row in inventory.definitions}
    required = {"struct", "field", "constructor", "impl", "associated_function", "function", "const", "extern_crate", "use"}
    impls = {dict(row.payload)["trait_impl"] for row in inventory.definitions if row.kind == "impl"}
    methods = sum(row.kind == "associated_function" for row in inventory.definitions)
    constructor = any(row.kind == "constructor" and dict(row.payload) == {"form": "function", "owner": "struct"}
                      for row in inventory.definitions)
    if not required <= kinds or impls != {False, True} or methods < 3 or not constructor:
        raise DefinitionProbeError("typed fixture obligations differ")


def probe_definition_driver(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    case = "trusted-definition-driver-build"
    try:
        built = builder.build_definition_driver(toolchain=toolchain, metadata_pins=metadata_pins,
                                                support_pins=support_pins, source_sha256=source_sha256, docker=docker)
        native = built["cases"][case]
        driver = _stream(native["streams"]["artifact"], compiler._frame_limits(case)[1])
        if (asdict(project_elf64(driver, architecture="x86_64")) != native["native_projection"]
                or type(built["tools"]) is not dict or not built["tools"]):
            raise DefinitionProbeError("definition driver build context is inconsistent")
    except (builder.DriverError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise DefinitionProbeError("definition driver build admission refused") from None
    runtime, inventory = {}, None
    try:
        for name, fixture in FIXTURES.items():
            profile = "definition-driver-" + name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/definition-fixture.rs": fixture}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]),
                (profile,), docker=docker
            )
            if name == "valid":
                payload = _stream(result["cases"][profile]["streams"]["artifact"], compiler.MAX_CAPTURE)
                inventory = decode_inventory(payload, profile="fixed-fixture")
                _premise(inventory)
            runtime[name] = result
        if any(result["tools"] != runtime["valid"]["tools"] for result in runtime.values()):
            raise DefinitionProbeError("definition fixture runtime contexts disagree")
    except (compiler.CompilerError, CaptureError, InventoryError, KeyError, ValueError, TypeError):
        raise DefinitionProbeError("isolated typed definition fixture refused") from None
    identity = lambda payload: {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}
    return _states() | {"build": built, "driver": identity(driver), "inventory": inventory.describe(),
                       "fixtures": {name: identity(payload) for name, payload in FIXTURES.items()}, "runtime": runtime,
                       "scripts": {"build": compiler._script(case),
                                   **{name: compiler._script("definition-driver-" + name) for name in FIXTURES}}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_definition_driver(**vars(args))
    except DefinitionProbeError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
