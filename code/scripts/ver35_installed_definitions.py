"""Admit installed source, pass fixed premises, then capture typed structure.

Application boundary only. No record authenticates the compiler or establishes
full effects, package honesty or release authority. VER35ai/ag/ah.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
import ver35_definition_probe as probe
import ver35_installed_compile as installed
from ver35_definitions import InventoryError, decode_inventory
from ver35_installed_capture import CaptureError, _stream

SCHEMA = "ver35-installed-definitions-diagnostic-v1"
BUILD_CASE = "trusted-definition-driver-build"
CASE = "definition-driver-installed"


class DefinitionCaptureError(Exception):
    """Fixed refusal without local paths, source, tool output or native bytes."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "capability_verdict": "not-evaluated", "semantic_completeness": "not-established",
            "build_receipt": "not-authenticated"}


def _stage(toolchain, run, members, driver, expected_tools):
    # Members originate only from _admit_codec, not an unchecked caller mapping.
    # Retain its immutable bytes and validate every destination with the existing
    # image-path policy before the shared budget/identity/runtime assembler.
    inputs = {"opt/rust/bin/ver35-definition-driver": driver}
    for name, payload in sorted(members.items()):
        try:
            destination = compiler.outer._image_path("/input/codec/" + name)
        except compiler.outer.ProbeError:
            raise compiler.CompilerError("installed definition image path refused") from None
        inputs[destination] = payload
    return probe._runtime_assets(toolchain, run, inputs, expected_tools)


def capture_installed_definitions(*, package, version, source_revision, artifact, git_dir, toolchain,
                                 metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir)
    except installed.InstalledCompileError:
        raise DefinitionCaptureError("installed definition source/export admission refused") from None
    try:
        fixed = probe.probe_definition_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                              source_sha256=source_sha256, docker=docker)
        native = fixed["build"]["cases"][BUILD_CASE]
        driver = _stream(native["streams"]["artifact"], compiler._frame_limits(BUILD_CASE)[1])
        identity = lambda value: {"sha256": hashlib.sha256(value).hexdigest(), "length": len(value)}
        if identity(driver) != fixed["driver"]:
            raise DefinitionCaptureError("passed definition driver identity differs")
        result = compiler._compiler_session(
            toolchain, lambda root, run: _stage(root, run, members, driver, fixed["build"]["tools"]), (CASE,), docker=docker
        )
        if result["tools"] != fixed["runtime"]["valid"]["tools"]:
            raise DefinitionCaptureError("installed definition runtime context differs")
        payload = _stream(result["cases"][CASE]["streams"]["artifact"], compiler.MAX_CAPTURE)
        inventory = decode_inventory(payload, profile="installed-codec")
    except (probe.DefinitionProbeError, compiler.CompilerError, CaptureError, InventoryError, KeyError, ValueError, TypeError):
        raise DefinitionCaptureError("isolated installed definition capture refused") from None
    return _states() | {"package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
                       "source_export_correspondence": "matched", "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                       "declaration": identity(members["required_capabilities.json"]),
                       "installed_members": {name: identity(value) for name, value in sorted(members.items())},
                       "fixtures": fixed, "runtime": result, "script": compiler._script(CASE), "inventory": inventory.describe()}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = capture_installed_definitions(**vars(args))
    except DefinitionCaptureError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
