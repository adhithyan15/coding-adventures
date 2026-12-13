"""Ten opaque instrumented peers preserve a sealed two-member source set.

Each production packet remains its own finite reference; neither profiles nor
matching outputs authenticate tools or prove semantic coverage. This owner
admits original inputs before tools and never accepts restored reports or
native overrides. Native profile interpretation is separate isolated work.
VER35cz.
"""

from __future__ import annotations

import copy
from dataclasses import asdict

import ver35_statement_probe as production
from ver35_coverage_frame import CoverageFrame

compiler, builder, sources = production.compiler, production.builder, production.sources
_identity, _stream = production._identity, production._stream
CASE = builder.INSTRUMENTED
MODE = "statement-coverage"
SCHEMA = "ver35-instrumented-statement-session-v1"


class StatementCoverageError(Exception):
    """Fixed refusal without native/profile/source bytes or private paths."""


def _instrumented(built, source):
    if (built["schema"] != "ver35-bundled-definition-coverage-build-v1"
            or built["driver_kind"] != "instrumented-bundled-local-definition-extractor"
            or built["instrumentation_request"] != "rust-llvm-line-only-v1" or built["source_bundle"] != source.describe()
            or type(built["tools"]) is not dict or not built["tools"] or set(built["cases"]) != {CASE}
            or built["invocations"] != {CASE: list(compiler._profile_argv(CASE))}):
        raise StatementCoverageError("statement coverage build role differs")
    row = built["cases"][CASE]
    raw = _stream(row["streams"]["artifact"], compiler._frame_limits(CASE)[1])
    if (type(row["returncode"]) is not int or row["returncode"] != 0
            or any(_stream(row["streams"][name], compiler.MAX_CAPTURE) for name in ("stdout", "stderr"))
            or asdict(production.project_elf64(raw, architecture="x86_64")) != row["native_projection"]
            or _identity(raw) != built["driver"]):
        raise StatementCoverageError("statement coverage native context differs")
    return raw


def _reference(reference, source):
    original = production._native(reference["build"], source)
    if (reference["schema"] != "ver35-bundled-statement-probe-v1" or reference["driver"] != _identity(original)
            or reference["source_bundle"] != source.describe() or set(reference["runtime"]) != set(production.FIXTURES)
            or reference["sources"] != {name: _identity(raw) for name, raw in production.FIXTURES.items()}
            or reference["intrinsic_feature_context"] != "fixed-bootstrap-core-intrinsics-fixture-only"
            or reference["scripts"] != {"statement-categories-"+name: compiler._script("statement-categories-"+name) for name in production.FIXTURES}):
        raise StatementCoverageError("statement coverage production fixture context differs")
    catalogs = []
    for name in production.FIXTURES:
        result = reference["runtime"][name]
        production._case(result, "statement-categories-"+name)
        catalogs.append(result["tools"])
    if (any(row != catalogs[0] for row in catalogs)
            or any(identity != reference["build"]["tools"].get(path) for row in catalogs for path, identity in row.items())):
        raise StatementCoverageError("statement coverage production tool contexts differ")
    return original


def _admit_case(result, case, *, schema, mode):
    if (type(result) is not dict or set(result) != {"schema", "capture_mode", "image", "tools", "cases", "invocations", "coverage_profiles"}
            or result["schema"] != schema or result["capture_mode"] != mode
            or set(result["cases"]) != {case} or result["invocations"] != {case: list(compiler._profile_argv(case))}
            or set(result["coverage_profiles"]) != {case}):
        raise StatementCoverageError("statement coverage runtime fields differ")
    row, captured = result["cases"][case], result["coverage_profiles"][case]
    if type(captured) is not dict or set(captured) != {"diagnostic", "raw_profile"}:
        raise StatementCoverageError("statement coverage profile fields differ")
    values = (row["returncode"], *(_stream(row["streams"][name], compiler.MAX_CAPTURE) for name in ("stdout", "stderr", "artifact")))
    profile = _stream(captured["raw_profile"], 512*1024)
    if (type(values[0]) is not int or not profile or sum(map(len, values[1:])) > 512*1024
            or compiler._case(case, values) != row
            or CoverageFrame(*values, profile).describe() != captured["diagnostic"]):
        raise StatementCoverageError("statement coverage packet or opaque profile differs")


def _case(result, case):
    # Preserve the original closed role; another owner must name its own
    # explicit schema/mode at the private data-only admission seam.
    _admit_case(result, case, schema=SCHEMA, mode=MODE)


def probe_statement_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_bundle_sha256": source_bundle_sha256, "docker": docker}
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        reference = production.probe_bundled_statements(**arguments)
        original = _reference(reference, source)
        built = builder.build_bundled_definition_coverage_driver(**arguments)
        driver = _instrumented(built, source)
        if original == driver or any(built[key] != reference["build"][key] for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input")):
            raise StatementCoverageError("statement coverage source-identical separate build differs")
        runtime = {}
        for name, raw in production.FIXTURES.items():
            case = "statement-categories-"+name
            inputs = {"opt/rust/bin/ver35-bundled-definition-driver": driver, "input/mir-fixture.rs": raw}
            staged = []

            def stage(root, run, inputs=inputs, staged=staged):
                payloads, tools = production._runtime_assets(root, run, inputs, built["tools"])
                staged.append(copy.deepcopy(tools))
                return payloads, tools

            result = compiler._compiler_session(toolchain, stage, (case,), docker=docker, capture=MODE)
            _case(result, case)
            if (len(staged) != 1 or result["tools"] != staged[0]
                    or any(identity != built["tools"].get(path) for path, identity in result["tools"].items())
                    or any(result[key] != reference["runtime"][name][key] for key in ("tools", "cases", "invocations"))):
                raise StatementCoverageError("statement coverage finite peer or tool context differs")
            runtime[name] = result
    except (builder.BundledBuildError, sources.SourceSnapshotError, builder.pure.SourceBundleError, production.StatementProbeError,
            compiler.CompilerError, production.NativeError, production.CaptureError, KeyError, ValueError, TypeError):
        raise StatementCoverageError("owned instrumented statement peers refused") from None
    return {"schema": "ver35-bundled-statement-coverage-probe-v1", "production": reference, "build": built,
            "source_bundle": source.describe(), "driver": _identity(driver), "runtime": runtime,
            "fixtures": {name: _identity(raw) for name, raw in production.FIXTURES.items()},
            "scripts": {"statement-categories-"+name: compiler._script("statement-categories-"+name, capture=MODE) for name in production.FIXTURES},
            "intrinsic_feature_context": "fixed-bootstrap-core-intrinsics-fixture-only", "diagnostic_only": True,
            "profile_format": "not-validated", "measurement_status": "not-measured", "production_artifact_coverage": "not-established",
            "source_binding": "not-established", "metadata_binding": "not-established", "effect_closure": "not-established",
            "semantic_completeness": "not-established", "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated"}
