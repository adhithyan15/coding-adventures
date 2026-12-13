"""Build only a closed retained producer source set inside the offline root.

The application owns its source/metadata/support snapshots and tool assembly.
Source-set identity is distinct from the legacy single-source hash and from
native coverage. Outputs are passively re-admitted, never executed here. Every
source/compiler/effect/origin/eligibility gap remains explicit. VER35cw.
"""

from __future__ import annotations

import copy
import hashlib
from dataclasses import asdict

import ver35_driver_build as legacy
import ver35_producer_source_snapshot as sources
from ver35_elf import NativeError, project_elf64
from ver35_installed_capture import CaptureError, _stream

compiler, metadata, pure = legacy.compiler, legacy.metadata, sources.pure
PRODUCTION = "trusted-bundled-definition-build"
INSTRUMENTED = "trusted-bundled-definition-coverage-build"


class BundledBuildError(Exception):
    """Fixed refusal without private source, tool/native streams or host paths."""


def _source(snapshot, pin):
    if (type(snapshot) is not sources.SourceSnapshot or type(snapshot.bundle) is not pure.SourceBundle
            or type(snapshot.bundle.members) is not tuple
            or any(type(member) is not pure.SourceMember or type(member.name) is not str for member in snapshot.bundle.members)
            or tuple(member.name for member in snapshot.bundle.members) != tuple(name for name, _ in pure.ROLES)):
        raise BundledBuildError("bundled producer source snapshot role differs")
    admitted = pure.decode_source_bundle(snapshot.bundle.canonical, {row.name: row.payload for row in snapshot.bundle.members}, expected_sha256=pin)
    return sources.SourceSnapshot(admitted)


def _stage(toolchain, run, source, snapshot, support):
    # Reuse the existing linker/runtime backend. Only fixed retained source
    # members and their canonical manifest acquire these closed image roles.
    max_files, max_bundle = compiler._bundle_limits("trusted-driver-build")
    inputs = {"input/producer-src/"+row.name: row.payload for row in source.bundle.members}
    inputs["input/producer-src/manifest.json"] = source.bundle.canonical
    inputs[legacy.LLVM_ALIAS] = legacy.LLVM_SCRIPT
    for asset in (*snapshot.assets, *support.assets):
        directory = "opt/rust/lib/" if asset.filename == "librustc_driver-62d0ff9ea62999cc.rmeta" else "input/compiler-metadata/"
        name = directory+asset.filename
        if name in inputs:
            raise compiler.CompilerError("bundled producer input roles collide")
        inputs[name] = asset.payload
    payloads, identities = legacy.linker._linker_tools_bundle(
        toolchain, run, input_files=len(inputs), input_bytes=sum(map(len, inputs.values())), profile="trusted-driver-build"
    )
    if not payloads.get(legacy.LLVM_TARGET):
        raise compiler.CompilerError("bundled producer LLVM link target is unavailable")
    for name, raw in sorted(inputs.items()):
        if name in payloads or len(payloads) >= max_files:
            raise compiler.CompilerError("bundled producer staging collides or exceeds file limit")
        payloads[name] = raw
    if sum(map(len, payloads.values())) > max_bundle:
        raise compiler.CompilerError("bundled producer staging exceeds byte limit")
    return payloads, identities


def _states(instrumented):
    return {"schema": "ver35-bundled-definition-coverage-build-v1" if instrumented else "ver35-bundled-definition-driver-build-v1",
            "driver_kind": "instrumented-bundled-local-definition-extractor" if instrumented else "bundled-typed-local-definition-extractor",
            "diagnostic_only": True, "source_correspondence": "not-established", "producer_origin": "not-authenticated",
            "build_receipt": "not-authenticated", "effect_closure": "not-established", "semantic_completeness": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated",
            "instrumentation_request": "rust-llvm-line-only-v1" if instrumented else "none",
            "coverage_mapping": "not-inspected", "measurement_status": "not-measured", "production_artifact_relation": "distinct-build-profile"}


def build_bundled_definition_driver(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    return _build(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                  source_bundle_sha256=source_bundle_sha256, docker=docker, instrumented=False)


def build_bundled_definition_coverage_driver(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    return _build(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                  source_bundle_sha256=source_bundle_sha256, docker=docker, instrumented=True)


def _build(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker, instrumented):
    try:
        source = _source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        snapshot = metadata.snapshot_compiler_metadata(metadata_pins)
        support = metadata.snapshot_compiler_support(support_pins)
    except (sources.SourceSnapshotError, pure.SourceBundleError, metadata.MetadataError, metadata.support.SupportError, OSError, ValueError, TypeError):
        raise BundledBuildError("bundled producer source or compiler input admission refused") from None
    case, staged = INSTRUMENTED if instrumented else PRODUCTION, []

    def stage(root, run):
        payloads, tools = _stage(root, run, source, snapshot, support)
        staged.append(copy.deepcopy(tools))
        return payloads, tools

    try:
        runtime = compiler._compiler_session(toolchain, stage, (case,), docker=docker)
        if (type(runtime) is not dict or set(runtime) != {"image", "tools", "cases", "invocations"}
                or len(staged) != 1 or type(staged[0]) is not dict or not staged[0] or runtime["tools"] != staged[0]
                or set(runtime["cases"]) != {case} or runtime["invocations"] != {case: list(compiler._profile_argv(case))}):
            raise BundledBuildError("bundled producer runtime context differs")
        native = runtime["cases"][case]
        if (type(native) is not dict or set(native) != {"returncode", "streams", "native_projection"}
                or type(native["streams"]) is not dict or set(native["streams"]) != {"stdout", "stderr", "artifact"}):
            raise BundledBuildError("bundled producer native fields differ")
        raw = _stream(native["streams"]["artifact"], compiler._frame_limits(case)[1])
        if (type(native["returncode"]) is not int or native["returncode"] != 0
                or any(_stream(native["streams"][name], compiler.MAX_CAPTURE) for name in ("stdout", "stderr"))
                or asdict(project_elf64(raw, architecture="x86_64")) != native["native_projection"]):
            raise BundledBuildError("bundled producer native context differs")
    except (compiler.CompilerError, NativeError, CaptureError, KeyError, ValueError, TypeError):
        raise BundledBuildError("isolated bundled producer build refused") from None
    return _states(instrumented) | {"source_bundle": source.describe(), "metadata": snapshot.describe(), "support": support.describe(),
                                    "driver": {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()},
                                    "llvm_linker_input": {"file": "/"+legacy.LLVM_ALIAS, "sha256": hashlib.sha256(legacy.LLVM_SCRIPT).hexdigest(),
                                                          "length": len(legacy.LLVM_SCRIPT)}, **runtime}
