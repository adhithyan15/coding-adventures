"""Reuse two owned native roles for thirteen finite peers, not new coverage.

The old22 owner supplies both builds and original ten peers. Three extra
production roots and three instrumented roots share those exact retained roles.
Only each packet joins its own context; profiles remain opaque and effects,
authenticated origin and release eligibility remain unresolved. VER35dd.
"""

from __future__ import annotations

import copy

import ver35_statement_extra_probe as extra

capture, production = extra.authority, extra.production
builder, sources, compiler = extra.builder, extra.sources, extra.compiler
_identity = extra._identity
MODE = "statement-extra-coverage"
SCHEMA = "ver35-instrumented-extra-statement-session-v1"


class ExtraCoverageError(Exception):
    """Fixed refusal without native/profile/source/report bytes or paths."""


def _owned(captured, source):
    reference, built = captured["production"], captured["build"]
    original = capture._reference(reference, source)
    driver = capture._instrumented(built, source)
    if (captured["schema"] != "ver35-bundled-statement-coverage-probe-v1" or captured["source_bundle"] != source.describe()
            or captured["driver"] != _identity(driver) or original == driver
            or any(built[key] != reference["build"][key] for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input"))
            or set(captured["runtime"]) != set(production.FIXTURES)
            or captured["fixtures"] != {name: _identity(raw) for name, raw in production.FIXTURES.items()}
            or captured["scripts"] != {"statement-categories-"+name: compiler._script("statement-categories-"+name, capture=capture.MODE) for name in production.FIXTURES}
            or captured["intrinsic_feature_context"] != "fixed-bootstrap-core-intrinsics-fixture-only"):
        raise ExtraCoverageError("extra coverage original source or build context differs")
    for name in production.FIXTURES:
        run = captured["runtime"][name]
        capture._case(run, "statement-categories-"+name)
        if any(run[key] != reference["runtime"][name][key] for key in ("tools", "cases", "invocations")):
            raise ExtraCoverageError("extra coverage original finite peer context differs")
    return original, driver


def probe_statement_extra_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        captured = capture.probe_statement_coverage(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                    source_bundle_sha256=source_bundle_sha256, docker=docker)
        original, driver = _owned(captured, source)
        reference, built = captured["production"], captured["build"]
        positive, observations = extra._runs(toolchain, reference, original, docker=docker)
        extra_production = extra._describe(reference, source, original, positive, observations)
        runtime = {}
        for name, raw in extra.FIXTURES.items():
            case = "statement-extra-"+name
            inputs = {"opt/rust/bin/ver35-bundled-definition-driver": driver, "input/mir-fixture.rs": raw}
            staged = []

            def stage(root, run, inputs=inputs, staged=staged):
                payloads, tools = production._runtime_assets(root, run, inputs, built["tools"])
                staged.append(copy.deepcopy(tools))
                return payloads, tools

            run = compiler._compiler_session(toolchain, stage, (case,), docker=docker, capture=MODE)
            capture._admit_case(run, case, schema=SCHEMA, mode=MODE)
            if (len(staged) != 1 or run["tools"] != staged[0]
                    or any(identity != built["tools"].get(path) for path, identity in run["tools"].items())
                    or any(run[key] != positive[name][key] for key in ("tools", "cases", "invocations"))):
                raise ExtraCoverageError("extra coverage instrumented finite peer or tools differ")
            runtime[name] = run
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, capture.StatementCoverageError,
            production.StatementProbeError, production.prior.ContextProbeError, extra.StatementExtraError, extra.ImportPolicyError,
            production.NativeError, production.CaptureError, production.statements.StatementError, compiler.CompilerError, KeyError, ValueError, TypeError):
        raise ExtraCoverageError("owned extra instrumented peers refused") from None
    return {"schema": "ver35-extra-statement-coverage-probe-v1", "original": captured, "extra_production": extra_production,
            "source_bundle": source.describe(), "driver": _identity(driver), "runtime": runtime,
            "sources": {name: _identity(raw) for name, raw in extra.FIXTURES.items()},
            "scripts": {"statement-extra-"+name: compiler._script("statement-extra-"+name, capture=MODE) for name in extra.FIXTURES},
            "intrinsic_feature_context": "original-copy-and-separate-assume-fixtures-only", "profile_format": "not-validated",
            "measurement_status": "not-measured", "production_artifact_coverage": "not-established", "source_binding": "not-established",
            "metadata_binding": "not-established", "type_place_operand_effects": "not-analyzed", "effect_closure": "not-established",
            "semantic_completeness": "not-established", "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated"}
