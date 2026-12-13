"""Bind four independent installed data views to one original input image.

No cross-invocation ID joins, source execution, implicit host providers or
qualification. Each view's policy and unknowns remain independent. VER35bh.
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
import ver35_installed_loader_views as loader_views
import ver35_use_probe as probe
import ver35_use_projection as uses
from ver35_core_import_policy import ImportPolicyError, check_core_imports
from ver35_elf import NativeError
from ver35_extern_projection import ExternError
from ver35_installed_capture import CaptureError, _stream
from ver35_loader_journal import LoaderJournalError
from ver35_source_map import SourceMapError

SCHEMA = "ver35-installed-use-views-diagnostic-v1"
CASES = (*loader_views.CASES, "use-installed")


class UseCaptureError(Exception):
    """Fixed refusal without raw source, producer strings, tools or paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established",
            "dependency_completeness": "not-established", "source_loader_completeness": "not-established",
            "metadata_loader": "not-covered", "producer_origin": "not-authenticated", "build_receipt": "not-authenticated"}


def _decode_views(runtime, sources):
    # Shared data admission; public assemblers still own original input,
    # native premises, complete runtime tools and scoped cleanup themselves.
    source_map, imports, import_policy, journal = loader_views._decode_views(runtime, sources)
    payload = _stream(runtime["cases"]["use-installed"]["streams"]["artifact"], uses.MAX_BYTES)
    projection = uses.decode_use_projection(payload, profile="core-alloc-v1")
    # Another invocation's passing policy cannot waive this snapshot's own
    # nested import obligations. Compiler-local numeric IDs stay unjoined.
    use_policy = check_core_imports(projection.extern_projection.canonical)
    return source_map, imports, import_policy, journal, projection, use_policy


def capture_installed_use_views(*, package, version, source_revision, artifact, git_dir, toolchain,
                               metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise UseCaptureError("installed use source/export admission refused") from None
    try:
        fixed = probe.probe_use_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                       source_sha256=source_sha256, docker=docker)
        loader = fixed["premises"]
        driver, built = views._native_context(loader["premises"])
        if any(views._identity(driver) != expected for expected in (fixed["driver"], loader["driver"])):
            raise UseCaptureError("installed use native coordinator identity differs")
        runtime = compiler._compiler_session(
            toolchain, lambda root, run: staging._stage(root, run, members, driver, built["tools"]), CASES, docker=docker
        )
        if runtime["tools"] != fixed["runtime"]["valid"]["tools"]:
            raise UseCaptureError("installed use runtime tool context differs")
        sources = {"/input/codec/" + name: members[name] for name in ("src/lib.rs", "src/capabilities.rs")}
        source_map, imports, import_policy, journal, projection, use_policy = _decode_views(runtime, sources)
    except (probe.UseProbeError, views.ExternCaptureError, compiler.CompilerError, CaptureError, SourceMapError,
            ExternError, ImportPolicyError, LoaderJournalError, uses.UseProjectionError,
            NativeError, KeyError, ValueError, TypeError):
        raise UseCaptureError("isolated installed use views refused") from None
    return _states() | {"package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
                       "source_export_correspondence": "matched", "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                       "declaration": views._identity(members["required_capabilities.json"]),
                       "installed_members": {name: views._identity(raw) for name, raw in sorted(members.items())},
                       "view_relation": "same-immutable-input-image", "compiler_local_ids": "not-joined",
                       "fixtures": fixed, "runtime": runtime, "scripts": {case: compiler._script(case) for case in CASES},
                       "source_map": source_map.describe(), "extern_projection": imports.describe(),
                       "import_policy": import_policy.describe(), "loader_journal": journal.describe(),
                       "use_projection": projection.describe(), "use_import_policy": use_policy.describe()}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = capture_installed_use_views(**vars(args))
    except UseCaptureError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
