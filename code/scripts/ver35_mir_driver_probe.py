"""Exercise only fixed typed MIR fixtures using the exact inventory-tested tool.

Application composition, not an effect analyzer, source proof or release judge.
All retained records are partial unauthenticated diagnostics. VER35ak/aj.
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
import ver35_definition_probe as inventory_probe
from ver35_elf import NativeError, project_elf64
from ver35_installed_capture import CaptureError, _stream
from ver35_mir_projection import ProjectionError, decode_projection

SCHEMA = "ver35-typed-mir-fixture-diagnostic-v1"
UNSUPPORTED = b"ver35 MIR projection unsupported\n"
DEFINITION_BUDGET = b"ver35 definition budget exceeded\n"
FIXTURES = {
    "valid": (b"#[derive(Debug, PartialEq)]\npub struct Sample(pub u32);\n"
              b"impl Sample { pub fn read(&self) -> u32 { self.0 } }\n"
              b"fn helper(x: u32) -> u32 { x.wrapping_add(1) }\n"
              b"pub fn local(x: u32) -> u32 { helper(x) }\n"
              b"pub fn callback(f: fn(u32) -> u32, x: u32) -> u32 { f(x) }\n"
              b"pub trait Reader { fn read(&self) -> u32; }\n"
              b"pub fn generic<T: Reader>(value: &T) -> u32 { value.read() }\n"
              b"pub const SEED: u32 = 7;\n"),
    "unsupported": b'pub fn assembly() { unsafe { core::arch::asm!(""); } }\n',
    "type-error": compiler.FIXTURES["type-error"],
    "definition-budget": b"pub struct DefinitionBudget(" + b",".join([b"pub u32"] * 4097) + b");\n",
}


class MirDriverError(Exception):
    """Fixed refusal without source, raw compiler streams or host paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established", "build_receipt": "not-authenticated"}


def _premise(projection):
    nodes = projection.inventory.definitions
    calls = tuple(block.callee for body in projection.bodies for block in body.blocks if block.callee is not None)
    methods = sum(nodes[body.owner].kind == "associated_function" for body in projection.bodies)
    unavailable = any(nodes[index].kind == "associated_function" for index in projection.unavailable_functions)
    omitted = {nodes[index].kind for index in projection.unprojected_mir_keys}
    if (methods < 3 or not unavailable or not {"const", "constructor"} <= omitted
            or not any(call.kind == "function-pointer" for call in calls)
            or not any(call.kind == "definition" and call.crate == 0 for call in calls)
            or not any(call.kind == "definition" and call.crate != 0 for call in calls)):
        raise MirDriverError("typed MIR fixture obligations differ")


def probe_typed_mir(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    case = "trusted-definition-driver-build"
    try:
        fixed = inventory_probe.probe_definition_driver(toolchain=toolchain, metadata_pins=metadata_pins,
                                                        support_pins=support_pins, source_sha256=source_sha256, docker=docker)
        native = fixed["build"]["cases"][case]
        driver = _stream(native["streams"]["artifact"], compiler._frame_limits(case)[1])
        identity = lambda value: {"sha256": hashlib.sha256(value).hexdigest(), "length": len(value)}
        if identity(driver) != fixed["driver"] or asdict(project_elf64(driver, architecture="x86_64")) != native["native_projection"]:
            raise MirDriverError("typed MIR driver identity or projection differs")
    except (inventory_probe.DefinitionProbeError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise MirDriverError("typed MIR build admission refused") from None
    runtime, projection = {}, None
    try:
        for name, fixture in FIXTURES.items():
            profile = "typed-mir-" + name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/mir-fixture.rs": fixture}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: inventory_probe._runtime_assets(root, run, inputs, fixed["build"]["tools"]),
                (profile,), docker=docker
            )
            if result["tools"] != fixed["runtime"]["valid"]["tools"]:
                raise MirDriverError("typed MIR runtime context differs")
            if name == "valid":
                payload = _stream(result["cases"][profile]["streams"]["artifact"], compiler.MAX_CAPTURE)
                projection = decode_projection(payload, profile="fixed-fixture")
                _premise(projection)
            runtime[name] = result
    except (compiler.CompilerError, CaptureError, ProjectionError, KeyError, ValueError, TypeError):
        raise MirDriverError("isolated typed MIR fixture refused") from None
    return _states() | {"inventory_fixtures": fixed, "driver": identity(driver), "projection": projection.describe(),
                       "fixtures": {name: identity(value) for name, value in FIXTURES.items()}, "runtime": runtime,
                       "scripts": {name: compiler._script("typed-mir-" + name) for name in FIXTURES}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_typed_mir(**vars(args))
    except MirDriverError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
