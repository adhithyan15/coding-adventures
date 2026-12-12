"""Compile three closed private alias controls, never execute package source.

Reuse original admitted bytes, passed native premises and existing isolated
compiler profile. Expected policy refusal is a finite observation, not an
authenticated receipt or package-honesty verdict. VER35bb.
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
from ver35_core_import_policy import ImportPolicyError, check_core_imports
from ver35_elf import NativeError
from ver35_extern_projection import ExternError, decode_extern_projection
from ver35_installed_capture import CaptureError, _stream

SCHEMA = "ver35-core-import-policy-probe-diagnostic-v1"
CASE = "extern-installed"
SUFFIXES = {"known-std": b"\nextern crate std as ver35_policy_std;\n",
            "core-as-std": b"\nextern crate core as std;\n",
            "self-as-std": b"\nextern crate self as std;\n"}
EXPECTED = {"known-std": ("std", "ver35_policy_std"), "core-as-std": ("core", "std"), "self-as-std": ("self", "std")}


class PolicyProbeError(Exception):
    """Fixed refusal without source, aliases, raw compiler data or paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established",
            "dependency_completeness": "not-established", "build_receipt": "not-authenticated"}


def _intended_binding(projection, name, original_count):
    declared, alias = EXPECTED[name]
    matching = [row for row in projection.bindings if (row.declared_name, row.alias) == (declared, alias)]
    if (len(projection.bindings) != original_count + 1 or len(matching) != 1
            or any(row.kind == "unresolved" for row in projection.bindings)):
        raise PolicyProbeError("import policy control binding premise differs")
    row = matching[0]
    if name == "self-as-std":
        valid = row.kind == "local-self" and row.crate == 0
    else:
        names = {crate.index: crate.name for crate in projection.crates}
        valid = row.kind == "external" and names.get(row.crate) == declared
    if not valid:
        raise PolicyProbeError("import policy control resolved identity differs")


def probe_core_import_policy(*, package, version, source_revision, artifact, git_dir, toolchain,
                             metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                   artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise PolicyProbeError("import policy control source/export admission refused") from None
    try:
        original = views._capture_admitted_views(inspected, members, version=version, source_revision=source_revision,
                                                 toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                 source_sha256=source_sha256, docker=docker)
        driver, built = views._native_context(original["fixtures"])
        controls = {}
        for name, suffix in SUFFIXES.items():
            source = members["src/lib.rs"] + suffix
            inputs = members | {"src/lib.rs": source}
            runtime = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: staging._stage(root, run, inputs, driver, built["tools"]),
                (CASE,), docker=docker
            )
            if runtime["tools"] != original["runtime"]["tools"]:
                raise PolicyProbeError("import policy control tool context differs")
            payload = _stream(runtime["cases"][CASE]["streams"]["artifact"], compiler.MAX_CAPTURE)
            projection = decode_extern_projection(payload, profile="core-alloc-v1")
            _intended_binding(projection, name, original["extern_projection"]["declaration_count"])
            policy_metadata = None
            try:
                checked = check_core_imports(payload)
            except ImportPolicyError:
                if name != "known-std":
                    raise PolicyProbeError("permitted import alias control policy refused") from None
                outcome = "expected-known-std-refusal"
            else:
                if name == "known-std":
                    raise PolicyProbeError("known standard-library control unexpectedly satisfied policy")
                outcome, policy_metadata = "baseline-satisfied-data-only", checked.describe()
            controls[name] = {"transformation": "append-fixed-" + name, "original_source": views._identity(members["src/lib.rs"]),
                              "suffix": views._identity(suffix), "source": views._identity(source),
                              "runtime": runtime, "script": compiler._script(CASE), "projection": projection.describe(),
                              "policy_outcome": outcome, "policy_metadata": policy_metadata}
    except (views.ExternCaptureError, compiler.CompilerError, CaptureError, ExternError, NativeError, KeyError, ValueError, TypeError):
        raise PolicyProbeError("isolated import policy compiler control refused") from None
    return _states() | {"installed": original, "controls": controls, "compiler_local_ids": "not-joined"}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("package", "version", "source-revision", "artifact", "git-dir", "toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_core_import_policy(**vars(args))
    except PolicyProbeError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
