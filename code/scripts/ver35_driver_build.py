"""Build a fixed candidate-free compiler driver only inside the offline root.

The native output is passively projected, never run here. External source pins
and opaque metadata snapshots are not an authenticated build receipt. VER35ac.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_metadata as metadata
import ver35_compiler_probe as compiler
import ver35_linker_probe as linker
from ver35_candidate import CandidateError, _read_identity

SCHEMA = "ver35-fixed-driver-build-v1"
SOURCE = Path(__file__).with_name("ver35_fixed_driver.rs")
DEFINITION_SOURCE = Path(__file__).with_name("ver35_definition_driver.rs")
MAX_SOURCE = 64 * 1024
LLVM_TARGET = "opt/rust/lib/libLLVM.so.23.1-rust-1.100.0-stable"
LLVM_ALIAS = "opt/rust/lib/libLLVM-23-rust-1.100.0-stable.so"
LLVM_SCRIPT = b"INPUT ( /opt/rust/lib/libLLVM.so.23.1-rust-1.100.0-stable )\n"


class DriverError(Exception):
    """Fixed refusal without payloads or host paths."""


def _profile(profile):
    # Closed trusted sources, never a caller-supplied path or compiler command.
    # Resolve SOURCE here so its original admission seam remains unchanged.
    if profile == "fixed":
        return SOURCE, "input/fixed-driver.rs", "trusted-driver-build", SCHEMA, "fixed-candidate-free-probe"
    if profile == "definitions":
        return (DEFINITION_SOURCE, "input/definition-driver.rs", "trusted-definition-driver-build",
                "ver35-definition-driver-build-v1", "typed-local-definition-extractor")
    if profile == "definitions-coverage":
        return (DEFINITION_SOURCE, "input/definition-driver.rs", "trusted-definition-coverage-build",
                "ver35-definition-coverage-driver-build-v1", "instrumented-local-definition-extractor")
    raise DriverError("trusted driver profile is unsupported")


def _stage(toolchain, run, snapshot, support, source, *, profile="fixed"):
    max_files, max_bundle = compiler._bundle_limits("trusted-driver-build")
    inputs = {_profile(profile)[1]: source, LLVM_ALIAS: LLVM_SCRIPT}
    for asset in (*snapshot.assets, *support.assets):
        # This dylib has split full metadata. Pair it beside the existing driver
        # runtime; avoid adding a second164MB copy in the input directory.
        directory = "opt/rust/lib/" if asset.filename == "librustc_driver-62d0ff9ea62999cc.rmeta" else "input/compiler-metadata/"
        name = directory + asset.filename
        if name in inputs:
            raise compiler.CompilerError("trusted driver input roles collide")
        inputs[name] = asset.payload
    payloads, identities = linker._linker_tools_bundle(
        toolchain, run, input_files=len(inputs), input_bytes=sum(map(len, inputs.values())), profile="trusted-driver-build"
    )
    if not payloads.get(LLVM_TARGET):
        raise compiler.CompilerError("trusted driver LLVM link target is unavailable")
    for name, payload in sorted(inputs.items()):
        if name in payloads or len(payloads) >= max_files:
            raise compiler.CompilerError("trusted driver staging collides or exceeds file limit")
        payloads[name] = payload
    if sum(map(len, payloads.values())) > max_bundle:
        raise compiler.CompilerError("trusted driver staging exceeds byte limit")
    return payloads, identities


def _states(profile="fixed"):
    _, _, _, schema, kind = _profile(profile)
    result = {"schema": schema, "diagnostic_only": True, "driver_kind": kind,
            "build_receipt": "not-authenticated", "source_correspondence": "not-established",
            "eligibility": "not-evaluated", "capability_verdict": "not-evaluated"}
    if profile == "definitions-coverage":
        result.update(instrumentation_request="rust-llvm-line-only-v1", coverage_mapping="not-inspected",
                      measurement_status="not-measured", production_artifact_relation="distinct-build-profile")
    return result


def build_fixed_driver(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    return _build(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                  source_sha256=source_sha256, docker=docker, profile="fixed")


def build_definition_driver(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    return _build(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                  source_sha256=source_sha256, docker=docker, profile="definitions")


def build_definition_coverage_driver(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    return _build(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                  source_sha256=source_sha256, docker=docker, profile="definitions-coverage")


def _build(*, toolchain, metadata_pins, support_pins, source_sha256, docker, profile):
    source_path, _, case, _, _ = _profile(profile)
    try:
        metadata.support._sha(source_sha256)
        snapshot = metadata.snapshot_compiler_metadata(metadata_pins)
        support = metadata.snapshot_compiler_support(support_pins)
        source_id, source = _read_identity(source_path, MAX_SOURCE, collect=True)
        if source_id["sha256"] != source_sha256:
            raise DriverError("fixed driver source identity differs")
    except (metadata.support.SupportError, metadata.MetadataError, CandidateError, OSError, ValueError, TypeError):
        raise DriverError("trusted driver input admission refused") from None
    try:
        result = compiler._compiler_session(
            toolchain, lambda root, run: _stage(root, run, snapshot, support, source, profile=profile), (case,), docker=docker
        )
    except compiler.CompilerError:
        raise DriverError("isolated fixed driver build failed") from None
    return _states(profile) | {"source": source_id, "metadata": snapshot.describe(), "support": support.describe(),
                       "llvm_linker_input": {"file": "/" + LLVM_ALIAS, "sha256": hashlib.sha256(LLVM_SCRIPT).hexdigest(),
                                             "length": len(LLVM_SCRIPT)}, **result}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = build_fixed_driver(**vars(args))
    except DriverError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
