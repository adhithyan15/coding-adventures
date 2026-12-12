"""Capture compiler-human-readable MIR from exact admitted source (VER35z).

This application boundary reuses the constrained compiler and source/export
admission. It does not interpret MIR semantics or produce a passing certificate.
The compiler/exporter share an identity; their output is unauthenticated data.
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

SCHEMA = "ver35-installed-mir-diagnostic-v1"
SELFTEST_SCHEMA = "ver35-fixed-mir-diagnostic-v1"


class MirError(Exception):
    """Fixed refusal without raw compiler output or host paths."""


def _states(schema):
    # No source text, producer statement, frame magic or pretty-printed path is
    # a semantic witness. These states cannot be upgraded by caller arguments.
    return {"schema": schema, "diagnostic_only": True,
            "eligibility": "not-evaluated", "capability_verdict": "not-evaluated",
            "semantic_completeness": "not-established", "build_receipt": "not-authenticated",
            "mir_format": "unstable-human-readable-text",
            "toolchain_profile": "rust-1.100.0-" + compiler.TARGET}


def probe_rust_mir(toolchain, *, docker=None):
    """Candidate-free positive premise; accepts no source, flags or command."""
    try:
        result = compiler._compiler_session(toolchain, compiler._compiler_bundle, ("mir-valid",), docker=docker)
    except compiler.CompilerError:
        raise MirError("isolated fixed MIR selftest failed") from None
    return _states(SELFTEST_SCHEMA) | result


def capture_installed_mir(*, package, version, source_revision, artifact, git_dir, toolchain, docker=None):
    try:
        inspected, members = installed._admit_codec(
            package=package, version=version, source_revision=source_revision, artifact=artifact, git_dir=git_dir
        )
        result = compiler._compiler_session(
            toolchain, lambda root, run: installed._stage(root, run, members, include_mir_fixture=True),
            ("mir-valid", "installed-codec-mir"), docker=docker
        )
    except installed.InstalledCompileError:
        raise MirError("installed MIR source/export admission refused") from None
    except compiler.CompilerError:
        raise MirError("isolated installed MIR capture failed") from None
    identity = lambda payload: {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}
    return _states(SCHEMA) | {
        "package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
        "source_export_correspondence": "matched",
        "artifact": {"sha256": inspected.sha256, "length": inspected.length},
        "declaration": identity(members["required_capabilities.json"]),
        "fixed_fixture": identity(compiler.FIXTURES["valid"]),
        "installed_members": {name: identity(payload) for name, payload in sorted(members.items())},
        **result,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--selftest", action="store_true", help="fixed candidate-free MIR premise only")
    parser.add_argument("--toolchain", required=True)
    context = ("package", "version", "source_revision", "artifact", "git_dir")
    for name in context:
        parser.add_argument("--" + name.replace("_", "-"))
    args = parser.parse_args(argv)
    supplied = [getattr(args, name) is not None for name in context]
    if args.selftest and any(supplied) or not args.selftest and not all(supplied):
        parser.error("choose fixed selftest alone or supply the complete installed source context")
    schema = SELFTEST_SCHEMA if args.selftest else SCHEMA
    try:
        if args.selftest:
            result = probe_rust_mir(args.toolchain)
        else:
            values = {name: getattr(args, name) for name in context}
            result = capture_installed_mir(**values, toolchain=args.toolchain)
    except MirError as error:
        print(json.dumps(_states(schema) | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
