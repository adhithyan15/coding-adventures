"""Admit exact installed codec bytes, then compile only inside the offline root.

This is a diagnostic, not an authenticated build receipt or source-to-binary
proof. Compiler/exporter output remains untrusted. Contract: VER35o.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
from release_gate import GateError, inspect_artifact
from ver35_candidate import CandidateError, _validate_metadata
from ver35_export import ExportError, check_codec_export, check_core_alloc_export
from ver35_source import (
    GitObjects,
    SourceError,
    admit_codec_source,
    admit_core_alloc_source,
)

SCHEMA = "ver35-installed-codec-compile-v1"


class InstalledCompileError(Exception):
    """Fixed refusal, never raw tool output or input paths."""


def _stage(toolchain, run, members, *, include_mir_fixture=False):
    if type(include_mir_fixture) is not bool:
        raise compiler.CompilerError("installed fixture selection is unsupported")
    # Only the trusted MIR assembler can request this one fixed premise. Reserve
    # it before selecting tools; never accept arbitrary extra source from callers.
    fixed = {"input/valid.rs": compiler.FIXTURES["valid"]} if include_mir_fixture else {}
    payloads, identities = compiler._toolchain_bundle(
        toolchain, run, input_bytes=sum(map(len, members.values())) + sum(map(len, fixed.values())),
        input_files=len(members) + len(fixed)
    )
    inputs = [("/input/codec/" + name, payload) for name, payload in sorted(members.items())]
    inputs += [("/" + name, payload) for name, payload in fixed.items()]
    for name, payload in inputs:
        destination = compiler.outer._image_path(name)
        if destination in payloads or len(payloads) >= compiler.MAX_FILES:
            raise compiler.CompilerError("installed codec staging collides or exceeds file limit")
        payloads[destination] = payload
    if sum(map(len, payloads.values())) > compiler.MAX_BUNDLE:
        raise compiler.CompilerError("installed codec staging exceeds byte limit")
    return payloads, identities


def _admit_codec(*, package, version, source_revision, artifact, git_dir, capture_compressed=False, core_alloc=False):
    if type(core_alloc) is not bool:
        raise InstalledCompileError("installed source profile selector is unsupported")
    if package != "code/packages/rust/wasm-leb128":
        raise InstalledCompileError("unsupported installed compilation profile")
    try:
        _validate_metadata("rust/wasm-leb128", version, "https://crates.io", source_revision)
        inspected = inspect_artifact(Path(artifact), expected_root=f"wasm-leb128-{version}",
                                     capture_compressed=capture_compressed)
        with GitObjects(git_dir) as reader:
            source = (admit_core_alloc_source if core_alloc else admit_codec_source)(source_revision, reader)
        (check_core_alloc_export if core_alloc else check_codec_export)(inspected.members, source, revision=source_revision, version=version)
    except (CandidateError, GateError, SourceError, ExportError, OSError, ValueError, TypeError):
        raise InstalledCompileError("installed source/export admission refused") from None
    # Carry the original immutable inspected payloads, never re-open a checked
    # archive path. The trusted assembler owns this dictionary; source never runs.
    members = dict(inspected.members)
    return inspected, members


def compile_installed_codec(*, package, version, source_revision, artifact, git_dir, toolchain, docker=None):
    inspected, members = _admit_codec(package=package, version=version, source_revision=source_revision,
                                    artifact=artifact, git_dir=git_dir)
    try:
        result = compiler._compiler_session(
            toolchain, lambda root, run: _stage(root, run, members), ("installed-codec",), docker=docker
        )
    except compiler.CompilerError:
        raise InstalledCompileError("isolated installed compilation failed") from None
    identity = lambda value: {"sha256": hashlib.sha256(value).hexdigest(), "length": len(value)}
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "build_receipt": "not-authenticated", "source_export_correspondence": "matched",
            "toolchain_profile": "rust-1.100.0-" + compiler.TARGET,
            "package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
            "artifact": {"sha256": inspected.sha256, "length": inspected.length},
            "declaration": identity(members["required_capabilities.json"]),
            "installed_members": {name: identity(value) for name, value in sorted(members.items())},
            **result}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = compile_installed_codec(**vars(args))
    except InstalledCompileError as error:
        print(json.dumps({"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
                          "status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
