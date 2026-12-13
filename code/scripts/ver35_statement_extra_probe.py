"""Closed positive witnesses target measured gaps without expanding old owners.

A compiler-only fixture must actually contain each intended local category;
compilation success, imported wrapper names and other snapshots' policies
cannot supply a missing witness. Native/source bytes remain unchanged and
coverage/effect/origin/eligibility claims remain open. VER35dc.
"""

from __future__ import annotations

import copy

import ver35_statement_coverage as authority
from ver35_core_import_policy import ImportPolicyError, check_core_imports

production, builder, sources, compiler = authority.production, authority.builder, authority.sources, authority.compiler
_identity = authority._identity
FIXTURES = {
    "scalar": (b"#![no_std]\nextern crate core as benign;\n"
               b"pub fn scalar(value: u8) -> ([u8; 4], [u8; 2], u8) { ([value; 4], [value, value ^ 1], !value) }\n"),
    "enum": (b"#![no_std]\nextern crate core as benign;\npub enum Choice { Empty, Word(u32) }\n"
             b"pub fn project(value: Choice) -> u32 { match value { Choice::Empty => 0, Choice::Word(word) => word } }\n"),
    "assume": (b"#![no_std]\n#![feature(core_intrinsics)]\n#![allow(internal_features)]\n#![deny(unsafe_op_in_unsafe_fn)]\n"
               b"extern crate core as benign;\npub unsafe fn assume_small(value: usize) -> usize {\n"
               b"    let valid = value < 1024;\n    unsafe { core::intrinsics::assume(valid); }\n    value\n}\n"),
}
WITNESSES = {"scalar": ("repeat", "aggregate", "unary-op"), "enum": ("discriminant",), "assume": ()}


class StatementExtraError(Exception):
    """Fixed refusal without source/native/diagnostic bytes or host paths."""


def _witness(value, name):
    detail = value.describe()
    if (not detail["statement_count"] or not detail["statement_categories"]["assign"]
            or any(not detail["rvalue_categories"][tag] for tag in WITNESSES[name])
            or name == "assume" and not detail["intrinsic_categories"]["assume"]):
        raise StatementExtraError("extra statement intended category witness differs")
    production.prior._intended(value.context, "valid")
    return check_core_imports(value.context.extern_projection.canonical)


def _runs(toolchain, reference, driver, *, docker):
    built = reference["build"]
    runtime, observed = {}, {}
    for name, raw in FIXTURES.items():
        case = "statement-extra-"+name
        inputs = {"opt/rust/bin/ver35-bundled-definition-driver": driver, "input/mir-fixture.rs": raw}
        staged = []

        def stage(root, run, inputs=inputs, staged=staged):
            payloads, tools = production._runtime_assets(root, run, inputs, built["tools"])
            staged.append(copy.deepcopy(tools))
            return payloads, tools

        result = compiler._compiler_session(toolchain, stage, (case,), docker=docker)
        values = production._case(result, case)
        if (len(staged) != 1 or result["tools"] != staged[0] or result["tools"] != reference["runtime"]["valid"]["tools"]
                or any(identity != built["tools"].get(path) for path, identity in result["tools"].items())):
            raise StatementExtraError("extra statement staged or parent tool context differs")
        value = production.statements.decode_statements(values[3])
        policy = _witness(value, name)
        observed[name] = {"statements": value.describe(), "import_policy": policy.describe(), "sdk_body_effects": "not-projected"}
        runtime[name] = result
    return runtime, observed


def _describe(reference, source, driver, runtime, observed):
    return {"schema": "ver35-extra-statement-probe-v1", "production": reference, "source_bundle": source.describe(), "driver": _identity(driver),
            "sources": {name: _identity(raw) for name, raw in FIXTURES.items()}, "runtime": runtime, "observations": observed,
            "scripts": {"statement-extra-"+name: compiler._script("statement-extra-"+name) for name in FIXTURES},
            "intrinsic_feature_context": "original-copy-and-separate-assume-fixtures-only", "native_coverage": "not-measured",
            "type_place_operand_effects": "not-analyzed", "instance_resolution": "not-resolved", "sdk_body_effects": "not-projected",
            "source_binding": "not-established", "metadata_binding": "not-established", "effect_closure": "not-established",
            "semantic_completeness": "not-established", "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated"}


def probe_statement_extras(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        reference = production.probe_bundled_statements(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                       source_bundle_sha256=source_bundle_sha256, docker=docker)
        driver = authority._reference(reference, source)
        runtime, observed = _runs(toolchain, reference, driver, docker=docker)
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, production.StatementProbeError,
            authority.StatementCoverageError, production.prior.ContextProbeError, compiler.CompilerError, production.NativeError,
            production.CaptureError, production.statements.StatementError, ImportPolicyError, KeyError, ValueError, TypeError):
        raise StatementExtraError("owned extra statement witnesses refused") from None
    return _describe(reference, source, driver, runtime, observed)
