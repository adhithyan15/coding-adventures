"""Link exact installed codec output with pinned support in a second offline guest.

Only passive data processing occurs on the host. No produced program runs here.
Identity/correspondence are diagnostic, not authenticated build or capability
certification. Contract: VER35r-installed-validator-link.md.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
import ver35_installed_compile as installed
import ver35_linker_probe as linker
from ver35_validator_support import SupportError, snapshot_validator_support

SCHEMA = "ver35-installed-validator-link-v1"


class ValidatorError(Exception):
    """Fixed refusal without raw compiler output or local paths."""


def _identity(payload):
    return {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}


def _inputs(library, declaration, support):
    # The conformance library has a fixed explicit extern role. Other roles
    # retain the captured Cargo basename for rustc's guest-only metadata search.
    payloads = {"input/installed/libwasm_leb128.rlib": library,
                "input/validator/required_capabilities.json": declaration,
                "input/validator/tests/runtime_capability.rs": support.harness}
    for asset in support.libraries:
        destination = ("input/validator/libcapability_runtime_conformance.rlib"
                       if asset.role == "capability_runtime_conformance" else "input/validator-libs/"+asset.filename)
        if destination in payloads:
            raise compiler.CompilerError("validator input roles collide")
        payloads[destination] = asset.payload
    return payloads


def _stage(toolchain, run, library, declaration, support):
    inputs = _inputs(library, declaration, support)
    payloads, identities = linker._linker_tools_bundle(
        toolchain, run, input_bytes=sum(map(len, inputs.values())), input_files=len(inputs)
    )
    for destination, payload in sorted(inputs.items()):
        name = compiler.outer._image_path("/"+destination)
        if name in payloads or len(payloads) >= compiler.MAX_FILES:
            raise compiler.CompilerError("validator staging collides or exceeds file limit")
        payloads[name] = payload
    if sum(map(len, payloads.values())) > compiler.MAX_BUNDLE:
        raise compiler.CompilerError("validator staging exceeds byte limit")
    return payloads, identities


def link_installed_validator(*, package, version, source_revision, artifact, git_dir, toolchain, support_pins, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir)
        support = snapshot_validator_support(support_pins)
    except (installed.InstalledCompileError, SupportError):
        raise ValidatorError("installed validator input admission refused") from None
    try:
        compiled = compiler._compiler_session(toolchain, lambda root, run: installed._stage(root, run, members),
                                              ("installed-codec",), docker=docker)
        # This record was just constructed from a checked bounded frame by the
        # trusted session. Keep its exact returned bytes; never re-open a path.
        library = base64.b64decode(compiled["cases"]["installed-codec"]["streams"]["artifact"]["base64"], validate=True)
        declaration = members["required_capabilities.json"]
        linked = compiler._compiler_session(toolchain, lambda root, run: _stage(root, run, library, declaration, support),
                                            ("installed-validator",), docker=docker)
    except compiler.CompilerError:
        raise ValidatorError("isolated installed validator build failed") from None
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "build_receipt": "not-authenticated", "source_export_correspondence": "matched",
            "package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
            "artifact": {"sha256": inspected.sha256, "length": inspected.length},
            "support": support.describe(), "link_inputs": {name: _identity(value) for name, value in sorted(
                _inputs(library, declaration, support).items())}, "compilation": compiled, "link": linked}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain", "support-pins"):
        parser.add_argument("--"+name, required=True)
    args = parser.parse_args(argv)
    try:
        result = link_installed_validator(**vars(args))
    except ValidatorError as error:
        print(json.dumps({"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
                          "status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
