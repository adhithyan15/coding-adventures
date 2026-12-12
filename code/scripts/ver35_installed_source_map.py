"""Admit core/alloc bytes before passed native premises and installed snapshot.

Application composition only; SourceMap correspondence is partial and never
an authenticated loader/import/dependency/effect or release receipt. VER35as.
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
import ver35_installed_compile as installed
import ver35_installed_definitions as staging
import ver35_source_map_probe as probe
from ver35_elf import NativeError, project_elf64
from ver35_installed_capture import CaptureError, _stream
from ver35_source_map import SourceMapError, decode_source_map

SCHEMA = "ver35-installed-source-map-diagnostic-v1"
BUILD_CASE = "trusted-definition-driver-build"
CASE = "source-map-installed"


class SourceMapCaptureError(Exception):
    """Fixed refusal without local paths, raw source, tools or native bytes."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "capability_verdict": "not-evaluated", "semantic_completeness": "not-established",
            "build_receipt": "not-authenticated"}


def _identity(payload):
    return {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}


def capture_installed_source_map(*, package, version, source_revision, artifact, git_dir, toolchain,
                                metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise SourceMapCaptureError("installed source map source/export admission refused") from None
    try:
        fixed = probe.probe_source_map(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                       source_sha256=source_sha256, docker=docker)
        inventory = fixed["mir_fixtures"]["inventory_fixtures"]
        built = inventory["build"]
        native = built["cases"][BUILD_CASE]
        driver = _stream(native["streams"]["artifact"], compiler._frame_limits(BUILD_CASE)[1])
        identity = _identity(driver)
        if (any(identity != expected for expected in (fixed["driver"], fixed["mir_fixtures"]["driver"], inventory["driver"]))
                or asdict(project_elf64(driver, architecture="x86_64")) != native["native_projection"]):
            raise SourceMapCaptureError("installed source map native identity or projection differs")
        result = compiler._compiler_session(
            toolchain, lambda root, run: staging._stage(root, run, members, driver, built["tools"]), (CASE,), docker=docker
        )
        if result["tools"] != fixed["runtime"]["valid"]["tools"]:
            raise SourceMapCaptureError("installed source map runtime tool context differs")
        payload = _stream(result["cases"][CASE]["streams"]["artifact"], 64 * 1024)
        # These bytes come from the one inspected snapshot, not a fresh read
        # of either checkout or archive after native premises have run.
        sources = {"/input/codec/" + name: members[name] for name in ("src/lib.rs", "src/capabilities.rs")}
        source_map = decode_source_map(payload, profile="core-alloc-v1", sources=sources)
    except (probe.SourceProbeError, compiler.CompilerError, CaptureError, SourceMapError, NativeError, KeyError, ValueError, TypeError):
        raise SourceMapCaptureError("isolated installed source map capture refused") from None
    return _states() | {"package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
                       "source_export_correspondence": "matched", "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                       "declaration": _identity(members["required_capabilities.json"]),
                       "installed_members": {name: _identity(raw) for name, raw in sorted(members.items())},
                       "fixtures": fixed, "runtime": result, "script": compiler._script(CASE), "source_map": source_map.describe()}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = capture_installed_source_map(**vars(args))
    except SourceMapCaptureError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
