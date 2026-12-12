"""Compile exact admitted codec bytes and fixed private construction controls.

Application boundary, not an effect analyzer or release judge. The original
and each intentionally modified source context stay distinct. VER35ao/ap.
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
from ver35_installed_capture import CaptureError, _stream
from ver35_rust_diagnostics import DiagnosticError, require_probe_refusal

SCHEMA = "ver35-no-std-construction-diagnostic-v2"
BINDING = b"\nmod capabilities;\n"
GENERATED_TYPE = b"\nconst _: crate::capabilities::PureCapabilities = crate::capabilities::PureCapabilities;\n"
# Fixed trusted transformations, never a caller-supplied patch or command.
# The metadata call is compiled only; no file is opened and no probe executes.
TRANSFORMS = {
    "positive": ("original", b""),
    "generated-type": ("append-generated-type", GENERATED_TYPE),
    "missing-module": ("remove-module-binding-and-append-generated-type", GENERATED_TYPE),
    "ambient-std": ("append-ambient-std", b'\npub fn ver35_ambient_std_probe() { let _ = std::fs::metadata("/input/ver35-no-std-probe"); }\n'),
    "unsafe": ("append-empty-unsafe", b"\npub fn ver35_unsafe_probe() { unsafe {} }\n"),
    "allow-override": ("append-unsafe-allow", b"\n#[allow(unsafe_code)]\npub fn ver35_unsafe_probe() { unsafe {} }\n"),
}


class ConstructionError(Exception):
    """Fixed refusal without raw compiler output, source or local paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "diagnostic_policy": "root-code-direct-primary-injected-utf8-bytes-v1",
            "capability_verdict": "not-evaluated", "semantic_completeness": "not-established",
            "build_receipt": "not-authenticated"}


def _identity(payload):
    return {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}


def _sources(original):
    # A deliberately narrow fixture prerequisite, not a Rust parser or module
    # closure proof. Refuse a changed layout rather than guessing a binding.
    if original.count(BINDING) != 1:
        raise ConstructionError("fixed module binding premise is unsupported")
    return {name: (original.replace(BINDING, b"\n", 1) if name == "missing-module" else original) + suffix
            for name, (_, suffix) in TRANSFORMS.items()}


def probe_nostd_codec(*, package, version, source_revision, artifact, git_dir, toolchain, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise ConstructionError("construction source/export admission refused") from None
    sources = _sources(members["src/lib.rs"])
    probes, tools = {}, None
    try:
        for name, source in sources.items():
            # A fresh mapping retains immutable admitted bytes for every other
            # member. Never reopen or overwrite an admitted archive/path.
            inputs = members | {"src/lib.rs": source}
            profile = "nostd-" + name
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: installed._stage(root, run, inputs), (profile,), docker=docker
            )
            if tools is None:
                tools = result["tools"]
            elif result["tools"] != tools:
                raise ConstructionError("construction compiler tool context differs")
            probes[name] = {"transformation": TRANSFORMS[name][0], "source": _identity(source),
                            "runtime": result, "script": compiler._script(profile)}
            if name not in ("positive", "generated-type"):
                # Compute offsets from our actual source assembly, never from
                # diagnostic prose/coordinates. Missing-module's original
                # unresolved references cannot stand in for the appended probe.
                suffix = TRANSFORMS[name][1]
                regions = ((len(source) - len(suffix), len(source)),)
                stderr = _stream(result["cases"][profile]["streams"]["stderr"], compiler.MAX_CAPTURE)
                probes[name]["structured_refusal"] = require_probe_refusal(
                    stderr, case=name, source=source, regions=regions
                ).describe()
    except (compiler.CompilerError, CaptureError, DiagnosticError, KeyError, ValueError, TypeError):
        raise ConstructionError("isolated construction premise or control refused") from None
    return _states() | {"package": "rust/wasm-leb128", "version": version, "source_revision": source_revision,
                       "source_profile": "core-alloc-v1", "source_export_correspondence": "matched",
                       "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                       "declaration": _identity(members["required_capabilities.json"]),
                       "installed_members": {name: _identity(value) for name, value in sorted(members.items())},
                       "probes": probes}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_nostd_codec(**vars(args))
    except ConstructionError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
