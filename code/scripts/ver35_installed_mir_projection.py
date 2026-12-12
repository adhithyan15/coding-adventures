"""Capture partial typed function MIR after exact source admission and fixtures.

Application boundary only; source/compiler semantics, effects and authority
remain unestablished. No caller-selected source, modes or commands. VER35am.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
import ver35_installed_compile as installed
import ver35_installed_definitions as staging
import ver35_mir_driver_probe as probe
from ver35_installed_capture import CaptureError, _stream
from ver35_mir_projection import ProjectionError, decode_projection

SCHEMA = "ver35-installed-mir-projection-diagnostic-v1"
BUILD_CASE = "trusted-definition-driver-build"
CASE = "typed-mir-installed"


class MirCaptureError(Exception):
    """Fixed refusal without source, native bytes, raw tools or host paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established", "build_receipt": "not-authenticated"}


def capture_installed_mir_projection(*, package, version, source_revision, artifact, git_dir, toolchain,
                                     metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir)
    except installed.InstalledCompileError:
        raise MirCaptureError("installed typed MIR source/export admission refused") from None
    try:
        fixed = probe.probe_typed_mir(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                     source_sha256=source_sha256, docker=docker)
        inventory = fixed["inventory_fixtures"]
        native = inventory["build"]["cases"][BUILD_CASE]
        driver = _stream(native["streams"]["artifact"], compiler._frame_limits(BUILD_CASE)[1])
        identity = lambda value: {"sha256": hashlib.sha256(value).hexdigest(), "length": len(value)}
        if identity(driver) != fixed["driver"] or fixed["driver"] != inventory["driver"]:
            raise MirCaptureError("installed typed MIR driver identity differs")
        result = compiler._compiler_session(
            toolchain, lambda root, run: staging._stage(root, run, members, driver, inventory["build"]["tools"]),
            (CASE,), docker=docker
        )
        if result["tools"] != fixed["runtime"]["valid"]["tools"]:
            raise MirCaptureError("installed typed MIR runtime context differs")
        payload = _stream(result["cases"][CASE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        projection = decode_projection(payload, profile="installed-codec")
    except (probe.MirDriverError, compiler.CompilerError, CaptureError, ProjectionError, KeyError, ValueError, TypeError):
        raise MirCaptureError("isolated installed typed MIR capture refused") from None
    return _states() | {"package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
                       "source_export_correspondence": "matched", "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                       "declaration": identity(members["required_capabilities.json"]),
                       "installed_members": {name: identity(value) for name, value in sorted(members.items())},
                       "fixtures": fixed, "runtime": result, "script": compiler._script(CASE), "projection": projection.describe()}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = capture_installed_mir_projection(**vars(args))
    except MirCaptureError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
