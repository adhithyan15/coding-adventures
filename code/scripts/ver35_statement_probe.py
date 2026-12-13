"""Own fixed statement witnesses under a fresh sealed producer build.

No report or candidate-selected source enters this application. Each retained
packet is independently decoded before its own import policy is checked;
missing pointer/intrinsic witnesses cannot be called a successful control.
Finite trusted-tool observations retain every unresolved effect gap. VER35cx.
"""

from __future__ import annotations

import copy
from dataclasses import asdict

import ver35_bundled_driver_build as builder
import ver35_callee_context_probe as prior
import ver35_mir_statements as statements
import ver35_statement_refusal as refusal
from ver35_core_import_policy import ImportPolicyError, check_core_imports
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError, project_elf64
from ver35_installed_capture import CaptureError, _stream

compiler, sources, _identity = builder.compiler, builder.sources, prior._identity
FIXTURES = dict(prior.FIXTURES) | {
    "pointer": (b"#![no_std]\nextern crate core as benign;\n"
                b"pub fn pointer(value: &mut u32) -> *mut u8 { (&raw mut *value) as *mut u8 }\n"),
    "sdk-copy": (b"#![no_std]\n#![deny(unsafe_op_in_unsafe_fn)]\nextern crate core as benign;\n"
                  b"pub unsafe fn copy_wrapper(source: *const u8, target: *mut u8, count: usize) {\n"
                  b"    let amount = count & 1;\n    unsafe { core::ptr::copy_nonoverlapping(source, target, amount); }\n}\n"),
    "intrinsic": (b"#![no_std]\n#![feature(core_intrinsics)]\n#![allow(internal_features)]\n#![deny(unsafe_op_in_unsafe_fn)]\n"
                  b"extern crate core as benign;\npub unsafe fn intrinsic(source: *const u8, target: *mut u8, count: usize) {\n"
                  b"    let amount = count & 1;\n    unsafe { core::intrinsics::copy_nonoverlapping(source, target, amount); }\n}\n"),
}


class StatementProbeError(Exception):
    """Fixed refusal without source/native/diagnostic streams or private paths."""


def _native(built, source):
    if (built["schema"] != "ver35-bundled-definition-driver-build-v1" or built["driver_kind"] != "bundled-typed-local-definition-extractor"
            or built["instrumentation_request"] != "none" or built["source_bundle"] != source.describe()
            or type(built["tools"]) is not dict or not built["tools"] or set(built["cases"]) != {builder.PRODUCTION}
            or built["invocations"] != {builder.PRODUCTION: list(compiler._profile_argv(builder.PRODUCTION))}):
        raise StatementProbeError("statement producer source or build role differs")
    native = built["cases"][builder.PRODUCTION]
    raw = _stream(native["streams"]["artifact"], compiler._frame_limits(builder.PRODUCTION)[1])
    if (type(native["returncode"]) is not int or native["returncode"] != 0
            or any(_stream(native["streams"][name], compiler.MAX_CAPTURE) for name in ("stdout", "stderr"))
            or asdict(project_elf64(raw, architecture="x86_64")) != native["native_projection"] or _identity(raw) != built["driver"]):
        raise StatementProbeError("statement producer native identity differs")
    return raw


def _case(result, case):
    if (type(result) is not dict or set(result) != {"image", "tools", "cases", "invocations"}
            or type(result["tools"]) is not dict or not result["tools"] or set(result["cases"]) != {case}
            or result["invocations"] != {case: list(compiler._profile_argv(case))}):
        raise StatementProbeError("statement runtime context differs")
    row = result["cases"][case]
    values = (row["returncode"], *(_stream(row["streams"][name], compiler.MAX_CAPTURE) for name in ("stdout", "stderr", "artifact")))
    if compiler._case(case, values) != row:
        raise StatementProbeError("statement runtime case data differs")
    return values


def _witness(value, name):
    detail = value.describe()
    if detail["statement_count"] == 0 or detail["statement_categories"]["assign"] == 0:
        raise StatementProbeError("statement fixed row or assignment witness differs")
    prior._intended(value.context, name if name in prior.ALIASES else "valid")
    if name in prior.ALIASES:
        prior._premise(value.context)
    elif name == "pointer":
        if not detail["rvalue_categories"]["raw-ptr"] or not detail["rvalue_categories"]["cast"]:
            raise StatementProbeError("statement pointer category witnesses differ")
    elif name == "sdk-copy":
        if not value.context.callees.definitions or any(detail["intrinsic_categories"].values()):
            raise StatementProbeError("statement opaque SDK wrapper premise differs")
    elif not detail["intrinsic_categories"]["copy-non-overlapping"]:
        raise StatementProbeError("statement intrinsic category witness differs")


def probe_bundled_statements(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        built = builder.build_bundled_definition_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                        source_bundle_sha256=source_bundle_sha256, docker=docker)
        driver = _native(built, source)
    except (builder.BundledBuildError, sources.SourceSnapshotError, builder.pure.SourceBundleError, NativeError, CaptureError,
            KeyError, ValueError, TypeError):
        raise StatementProbeError("statement owned producer admission refused") from None
    runtime, observed, matched, catalog = {}, {}, None, None
    try:
        for name, raw in FIXTURES.items():
            case = "statement-categories-"+name
            inputs = {"opt/rust/bin/ver35-bundled-definition-driver": driver, "input/mir-fixture.rs": raw}
            staged = []

            def stage(root, run, inputs=inputs, staged=staged):
                payloads, tools = _runtime_assets(root, run, inputs, built["tools"])
                staged.append(copy.deepcopy(tools))
                return payloads, tools

            result = compiler._compiler_session(toolchain, stage, (case,), docker=docker)
            values = _case(result, case)
            if (len(staged) != 1 or result["tools"] != staged[0]
                    or any(identity != built["tools"].get(path) for path, identity in result["tools"].items())):
                raise StatementProbeError("statement runtime tools differ from build subset")
            if catalog is None:
                catalog = copy.deepcopy(result["tools"])
            elif result["tools"] != catalog:
                raise StatementProbeError("statement runtime tool catalogs differ")
            if case in compiler.STATEMENT_POSITIVES:
                value = statements.decode_statements(values[3])
                _witness(value, name)
                checked = None
                try:
                    checked = check_core_imports(value.context.extern_projection.canonical)
                except ImportPolicyError:
                    if name != "std":
                        raise StatementProbeError("statement permitted policy refused") from None
                    outcome = "expected-known-std-refusal"
                else:
                    if name == "std":
                        raise StatementProbeError("statement actual std unexpectedly satisfied policy")
                    outcome = "baseline-satisfied-data-only"
                observed[name] = {"statements": value.describe(), "policy_outcome": outcome,
                                  "import_policy": None if checked is None else checked.describe(), "sdk_body_effects": "not-projected"}
            elif name == "type-error":
                matched = refusal.require_statement_type_error(values[2])
            runtime[name] = result
    except (compiler.CompilerError, statements.StatementError, prior.ContextProbeError, refusal.StatementRefusalError, CaptureError,
            KeyError, ValueError, TypeError):
        raise StatementProbeError("isolated fixed statement controls refused") from None
    return {"schema": "ver35-bundled-statement-probe-v1", "build": built, "source_bundle": source.describe(), "driver": _identity(driver),
            "runtime": runtime, "observations": observed, "refusal": matched.describe(),
            "scripts": {"statement-categories-"+name: compiler._script("statement-categories-"+name) for name in FIXTURES},
            "intrinsic_feature_context": "fixed-bootstrap-core-intrinsics-fixture-only",
            "sources": {name: _identity(raw) for name, raw in FIXTURES.items()}, "source_correspondence": "owned-fixed-fixtures",
            "producer_context": "owned-one-TyCtxt-under-tool-trust", "producer_origin": "not-authenticated", "build_receipt": "not-authenticated",
            "source_binding": "not-established", "metadata_binding": "not-established", "type_place_operand_effects": "not-analyzed",
            "effect_closure": "not-established", "semantic_completeness": "not-established", "native_coverage": "not-measured",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
