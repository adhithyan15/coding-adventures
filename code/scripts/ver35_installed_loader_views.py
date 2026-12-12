"""Bind original installed source/import/loader views to one immutable image.

Three independent compiler invocations, no joining of compiler-local IDs.
All byte/policy/journal observations remain partial unauthenticated data.
VER35be; no source override, real-loader fallback or release authority.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
import ver35_installed_compile as installed
import ver35_installed_definitions as staging
import ver35_installed_extern_views as views
import ver35_loader_journal as loader
import ver35_loader_probe as probe
from ver35_core_import_policy import ImportPolicyError, check_core_imports
from ver35_elf import NativeError
from ver35_extern_projection import ExternError, decode_extern_projection
from ver35_installed_capture import CaptureError, _stream
from ver35_source_map import SourceMapError, decode_source_map

SCHEMA = "ver35-installed-loader-views-diagnostic-v1"
CASES = ("source-map-installed", "extern-installed", "loader-installed")


class LoaderCaptureError(Exception):
    """Fixed refusal without raw candidate, request, tool or caller-path data."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established",
            "source_loader_completeness": "not-established", "metadata_loader": "not-covered",
            "build_receipt": "not-authenticated"}


def _decode_views(runtime, sources):
    # Shared data admission only. Both assemblers own their native premises,
    # immutable source staging, complete tools and runtime/cleanup boundaries.
    source_map = decode_source_map(_stream(runtime["cases"][CASES[0]]["streams"]["artifact"], 64 * 1024),
                                   profile="core-alloc-v1", sources=sources)
    extern_bytes = _stream(runtime["cases"][CASES[1]]["streams"]["artifact"], compiler.MAX_CAPTURE)
    projection = decode_extern_projection(extern_bytes, profile="core-alloc-v1")
    import_policy = check_core_imports(extern_bytes)
    journal_bytes = _stream(runtime["cases"][CASES[2]]["streams"]["artifact"], loader.MAX_BYTES)
    journal = loader.require_preloaded_reads(journal_bytes, profile="core-alloc-v1", sources=sources)
    return source_map, projection, import_policy, journal


def capture_installed_loader_views(*, package, version, source_revision, artifact, git_dir, toolchain,
                                  metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise LoaderCaptureError("installed source loader source/export admission refused") from None
    try:
        fixed = probe.probe_source_loader(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                          source_sha256=source_sha256, docker=docker)
        driver, built = views._native_context(fixed["premises"])
        if views._identity(driver) != fixed["driver"]:
            raise LoaderCaptureError("passed source loader native identity differs")
        runtime = compiler._compiler_session(
            toolchain, lambda root, run: staging._stage(root, run, members, driver, built["tools"]), CASES, docker=docker
        )
        if runtime["tools"] != fixed["runtime"]["valid"]["tools"]:
            raise LoaderCaptureError("installed source loader tool context differs")
        sources = {"/input/codec/" + name: members[name] for name in ("src/lib.rs", "src/capabilities.rs")}
        source_map, projection, import_policy, journal = _decode_views(runtime, sources)
    except (probe.LoaderProbeError, views.ExternCaptureError, compiler.CompilerError, CaptureError, SourceMapError,
            ExternError, ImportPolicyError, loader.LoaderJournalError, NativeError, KeyError, ValueError, TypeError):
        raise LoaderCaptureError("isolated installed source loader views refused") from None
    return _states() | {"package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
                       "source_export_correspondence": "matched", "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                       "declaration": views._identity(members["required_capabilities.json"]),
                       "installed_members": {name: views._identity(raw) for name, raw in sorted(members.items())},
                       "view_relation": "same-immutable-input-image", "compiler_local_ids": "not-joined",
                       "fixtures": fixed, "runtime": runtime, "scripts": {case: compiler._script(case) for case in CASES},
                       "source_map": source_map.describe(), "extern_projection": projection.describe(),
                       "import_policy": import_policy.describe(), "loader_journal": journal.describe()}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = capture_installed_loader_views(**vars(args))
    except LoaderCaptureError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
