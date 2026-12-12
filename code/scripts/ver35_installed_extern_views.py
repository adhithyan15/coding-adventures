"""Admit one core archive, then collect independent source/import data views.

One immutable input image, two isolated compiler invocations. Local numeric
IDs are not joined; a closed import policy refuses known snapshot violations.
All results remain partial unauthenticated data. VER35av/VER35ba.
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
import ver35_extern_probe as probe
import ver35_installed_compile as installed
import ver35_installed_definitions as staging
from ver35_core_import_policy import ImportPolicyError, check_core_imports
from ver35_elf import NativeError, project_elf64
from ver35_extern_projection import ExternError, decode_extern_projection
from ver35_installed_capture import CaptureError, _stream
from ver35_source_map import SourceMapError, decode_source_map

SCHEMA = "ver35-installed-extern-views-diagnostic-v2"
BUILD_CASE = "trusted-definition-driver-build"
CASES = ("source-map-installed", "extern-installed")


class ExternCaptureError(Exception):
    """Fixed refusal without caller paths, source, raw tools or native bytes."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "capability_verdict": "not-evaluated", "semantic_completeness": "not-established", "build_receipt": "not-authenticated"}


def _identity(payload):
    return {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}


def _native_context(fixed):
    # Reusable private composition over owned premise output, not an input
    # receipt interface. Re-admit bytes before assigning another native role.
    source = fixed["source_fixtures"]
    inventory = source["mir_fixtures"]["inventory_fixtures"]
    built = inventory["build"]
    native = built["cases"][BUILD_CASE]
    driver = _stream(native["streams"]["artifact"], compiler._frame_limits(BUILD_CASE)[1])
    identity = _identity(driver)
    if (any(identity != expected for expected in (fixed["driver"], source["driver"], source["mir_fixtures"]["driver"], inventory["driver"]))
            or asdict(project_elf64(driver, architecture="x86_64")) != native["native_projection"]):
        raise ExternCaptureError("installed extern native identity or projection differs")
    return driver, built


def capture_installed_extern_views(*, package, version, source_revision, artifact, git_dir, toolchain,
                                  metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise ExternCaptureError("installed extern source/export admission refused") from None
    return _capture_admitted_views(inspected, members, version=version, source_revision=source_revision, toolchain=toolchain,
                                   metadata_pins=metadata_pins, support_pins=support_pins, source_sha256=source_sha256, docker=docker)


def _capture_admitted_views(inspected, members, *, version, source_revision, toolchain,
                            metadata_pins, support_pins, source_sha256, docker=None):
    # Both closed public assemblers admit source/export before arriving here.
    # Retained immutable bytes prevent a second read from selecting new input.
    try:
        fixed = probe.probe_extern_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                         source_sha256=source_sha256, docker=docker)
        driver, built = _native_context(fixed)
        result = compiler._compiler_session(
            toolchain, lambda root, run: staging._stage(root, run, members, driver, built["tools"]), CASES, docker=docker
        )
        if result["tools"] != fixed["runtime"]["valid"]["tools"]:
            raise ExternCaptureError("installed extern runtime tool context differs")
        sources = {"/input/codec/" + name: members[name] for name in ("src/lib.rs", "src/capabilities.rs")}
        source_map = decode_source_map(_stream(result["cases"][CASES[0]]["streams"]["artifact"], 64 * 1024),
                                       profile="core-alloc-v1", sources=sources)
        payload = _stream(result["cases"][CASES[1]]["streams"]["artifact"], compiler.MAX_CAPTURE)
        projection = decode_extern_projection(payload, profile="core-alloc-v1")
        # The policy owns its independent fixed-context byte admission. A
        # plausible data snapshot cannot bypass known import refusals, and
        # matching it still cannot establish dependency/body/effect closure.
        import_policy = check_core_imports(payload)
    except (probe.ExternProbeError, compiler.CompilerError, CaptureError, SourceMapError, ExternError, ImportPolicyError,
            NativeError, KeyError, ValueError, TypeError):
        raise ExternCaptureError("isolated installed extern views refused") from None
    return _states() | {"package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
                       "source_export_correspondence": "matched", "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                       "declaration": _identity(members["required_capabilities.json"]),
                       "installed_members": {name: _identity(raw) for name, raw in sorted(members.items())},
                       "view_relation": "same-immutable-input-image", "compiler_local_ids": "not-joined",
                       "fixtures": fixed, "runtime": result, "scripts": {case: compiler._script(case) for case in CASES},
                       "source_map": source_map.describe(), "extern_projection": projection.describe(),
                       "import_policy": import_policy.describe()}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = capture_installed_extern_views(**vars(args))
    except ExternCaptureError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
