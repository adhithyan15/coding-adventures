"""Exercise only a fixed compiler callback in separately staged offline roots.

The exact built bytes stay in memory. No host execution or candidate context.
Local definition counts remain self-reported finite diagnostics, not semantics.
Contract: VER35af. The build and both runtime roots have separate owned cleanup.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_metadata as metadata
import ver35_compiler_probe as compiler
import ver35_driver_build as builder
from ver35_elf import NativeError, project_elf64
from ver35_installed_capture import CaptureError, _stream

SCHEMA = "ver35-fixed-driver-probe-v1"


class DriverProbeError(Exception):
    """Fixed refusal without raw tool output, native bytes or host paths."""


def _stage(toolchain, run, driver, fixture, expected_tools):
    return _runtime_assets(toolchain, run, {"opt/rust/bin/ver35-fixed-driver": driver,
                                          "input/fixed-driver-fixture.rs": fixture}, expected_tools)


def _runtime_assets(toolchain, run, inputs, expected_tools):
    # Only trusted fixed-profile assemblers select these image paths/bytes.
    # This private shared seam has no public arbitrary-input application entry.
    payloads, identities = compiler._toolchain_bundle(
        toolchain, run, input_files=len(inputs), input_bytes=sum(map(len, inputs.values()))
    )
    # Development/support inputs belong only to the build. The ordinary tool
    # snapshot must match the selected build context, including complete entry
    # coverage. This still relies on trusted immutable host tools and adapters.
    forbidden = metadata.FILENAMES | metadata.SUPPORT_FILENAMES
    if any(name.rsplit("/", 1)[-1] in forbidden for name in payloads):
        raise compiler.CompilerError("development assets reached the fixed runtime root")
    if (not identities or set(identities) != {"/" + name for name in payloads}
            or any(identity != expected_tools.get(name) for name, identity in identities.items())):
        raise compiler.CompilerError("fixed driver runtime tool context differs")
    for name, payload in inputs.items():
        if name in payloads or len(payloads) >= compiler.MAX_FILES:
            raise compiler.CompilerError("fixed driver runtime staging collides or exceeds file limit")
        payloads[name] = payload
    if sum(map(len, payloads.values())) > compiler.MAX_BUNDLE:
        raise compiler.CompilerError("fixed driver runtime staging exceeds byte limit")
    return payloads, identities


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "capability_verdict": "not-evaluated", "semantic_completeness": "not-established",
            "build_receipt": "not-authenticated"}


def probe_fixed_driver(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        built = builder.build_fixed_driver(toolchain=toolchain, metadata_pins=metadata_pins,
                                           support_pins=support_pins, source_sha256=source_sha256, docker=docker)
        native = built["cases"]["trusted-driver-build"]
        driver = _stream(native["streams"]["artifact"], compiler._frame_limits("trusted-driver-build")[1])
        projection = project_elf64(driver, architecture="x86_64")
        if asdict(projection) != native["native_projection"] or type(built["tools"]) is not dict or not built["tools"]:
            raise DriverProbeError("fixed driver build context is inconsistent")
    except (builder.DriverError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise DriverProbeError("fixed driver build admission refused") from None
    fixtures = {name: compiler.FIXTURES[name] for name in ("valid", "type-error")}
    runtime = {}
    try:
        for name, fixture in fixtures.items():
            case = "fixed-driver-" + name
            result = compiler._compiler_session(
                toolchain,
                lambda root, run, fixture=fixture: _stage(root, run, driver, fixture, built["tools"]),
                (case,), docker=docker
            )
            if name == "valid" and result["cases"][case]["local_definition_count"] != 4:
                raise DriverProbeError("fixed callback premise count differs")
            runtime[name] = result
        if runtime["valid"]["tools"] != runtime["type-error"]["tools"]:
            raise DriverProbeError("fixed callback runtime contexts disagree")
    except (compiler.CompilerError, KeyError, ValueError, TypeError):
        raise DriverProbeError("isolated fixed callback probe refused") from None
    identity = lambda payload: {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}
    return _states() | {"build": built, "driver": identity(driver),
                       "fixtures": {name: identity(payload) for name, payload in fixtures.items()}, "runtime": runtime,
                       "scripts": {"build": compiler._script("trusted-driver-build"),
                                   **{name: compiler._script("fixed-driver-" + name) for name in fixtures}}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_fixed_driver(**vars(args))
    except DriverProbeError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
